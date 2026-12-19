//! Единая политика открытия вложений — для чтения письма, пересылки и редактора.
//!
//! Раньше проверки жили только в «открыть вложение из письма», а файл, приложенный
//! к новому письму, открывался системной программой напрямую. Из-за этого защита
//! зависела от того, из какого окна открывают один и тот же документ.
//!
//! Здесь одно место: разрешённые форматы, документы с макросами (только после явного
//! подтверждения) и защитная метка «файл из интернета» для вложений из недоверенной почты.

use std::path::Path;

use crate::error::{AppError, Result};

/// Откуда взялся файл: собственный файл пользователя или вложение из письма.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    /// Файл выбран пользователем на своём диске — он уже на машине, метка не нужна.
    Local,
    /// Вложение из письма (в том числе из пересылаемого) — недоверенный источник.
    Mail,
}

/// Можно ли открывать файл. Для `Mail` действует белый список форматов, а документы
/// с макросами требуют явного подтверждения.
pub fn check(name: &str, trust: Trust, allow_macros: bool) -> Result<()> {
    if trust == Trust::Mail {
        if !crate::dragout::openable(name) {
            return Err(AppError::Other(format!(
                "«{name}» нельзя открыть прямо из письма — сохраните файл и проверьте его перед открытием"
            )));
        }
        if crate::dragout::has_macros(name) && !allow_macros {
            return Err(AppError::Other(format!(
                "«{name}» может содержать макросы — откройте его, только если доверяете отправителю (нужно подтверждение)"
            )));
        }
    }
    Ok(())
}

/// Подготовка перед системным открытием: вложения из писем помечаем как файлы из
/// интернета (на Windows — Mark of the Web, Office откроет в защищённом просмотре).
pub fn prepare(path: &Path, trust: Trust) {
    if trust == Trust::Mail {
        crate::dragout::mark_from_internet(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executable_files_are_not_opened_from_mail() {
        for bad in ["setup.exe", "отчёт.docx.exe", "run.bat", "x.ps1", "x.js", "x.lnk"] {
            assert!(check(bad, Trust::Mail, true).is_err(), "{bad}");
            // Свой файл пользователь открывает сам — белый список к нему не применяется.
            assert!(check(bad, Trust::Local, true).is_ok(), "{bad}");
        }
    }

    #[test]
    fn documents_open_but_macros_need_confirmation() {
        assert!(check("Отчёт.docx", Trust::Mail, false).is_ok());
        assert!(check("план.pdf", Trust::Mail, false).is_ok());
        assert!(check("Расчёт.xlsm", Trust::Mail, false).is_err());
        assert!(check("Расчёт.xlsm", Trust::Mail, true).is_ok());
        assert!(check("Расчёт.xlsm", Trust::Local, false).is_ok());
        for legacy in ["письмо.doc", "шаблон.DOT", "старый.xls", "old.XLT", "слайды.ppt", "показ.pps"] {
            assert!(check(legacy, Trust::Mail, false).is_err(), "{legacy}");
            assert!(check(legacy, Trust::Mail, true).is_ok(), "{legacy}");
            assert!(check(legacy, Trust::Local, false).is_ok(), "{legacy}");
        }
    }
}
