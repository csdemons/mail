import type { CSSProperties } from 'react'

/** Еловая ветка для верхней кромки окна письма. Иголки считаются один раз при загрузке
 *  модуля; сам орнамент статичен и не требует запросов к сети или отдельных картинок. */
const NEEDLES = Array.from({ length: 38 }, (_, i) => {
  const x = 8 + i * 7.4
  const y = 9 + 15 * Math.pow(x / 300, 1.35)
  const up = 7 + (i % 3) * 1.6
  const down = 6 + ((i + 1) % 3) * 1.5
  return `M${x.toFixed(1)} ${y.toFixed(1)}l${(-up * 0.62).toFixed(1)} ${(-up).toFixed(1)}` +
    `M${x.toFixed(1)} ${y.toFixed(1)}l${(-down * 0.55).toFixed(1)} ${down.toFixed(1)}`
}).join(' ')

const STEM = 'M0 9 C 70 8, 180 14, 300 24'
const BALLS = [
  { x: 100, r: 5.5, color: 'var(--ny-red)' },
  { x: 185, r: 6.5, color: 'var(--ny-gold)' },
  { x: 258, r: 4.5, color: 'var(--ny-blue)' },
]

const FLAKES = [
  { left: 5, size: 7, delay: -1.2, duration: 9.5 },
  { left: 16, size: 5, delay: -4.6, duration: 11.2 },
  { left: 29, size: 9, delay: -0.4, duration: 12.8 },
  { left: 41, size: 6, delay: -3.1, duration: 10.4 },
  { left: 54, size: 5, delay: -5.5, duration: 13.5 },
  { left: 66, size: 8, delay: -2.2, duration: 11.8 },
  { left: 79, size: 6, delay: -4.1, duration: 9.8 },
  { left: 92, size: 7, delay: -0.9, duration: 12.2 },
]

const SNOWFLAKE = 'M12 2v20M4.6 6.6l14.8 10.8M19.4 6.6 4.6 17.4M9.6 3.8 12 6.2l2.4-2.4M9.6 20.2 12 17.8l2.4 2.4'

function Branch({ side }: { side: 'left' | 'right' }) {
  return (
    <svg className={`ny-branch ny-branch-${side}`} viewBox="0 0 300 44" preserveAspectRatio="xMidYMid meet" aria-hidden="true" focusable="false">
      <path className="ny-stem" d={STEM} />
      <path className="ny-needles" d={NEEDLES} />
      {BALLS.map((b) => {
        const stemY = 9 + 15 * Math.pow(b.x / 300, 1.35)
        const ballY = stemY + 6 + b.r
        return (
          <g key={b.x}>
            <line className="ny-string" x1={b.x} y1={stemY} x2={b.x} y2={ballY - b.r} />
            <circle cx={b.x} cy={ballY - b.r} r="1.25" fill="var(--ny-gold)" />
            <circle className="ny-ball" cx={b.x} cy={ballY} r={b.r} fill={b.color} />
            <circle cx={b.x - b.r * 0.32} cy={ballY - b.r * 0.32} r={b.r * 0.22} fill="#fff" opacity="0.62" />
          </g>
        )
      })}
    </svg>
  )
}

/** Декоративная верхняя кромка окна письма: ветки, шарики и несколько снежинок.
 *  Только интерфейс: не входит в HTML письма и не перехватывает события указателя. */
export default function NewYearOrnament() {
  return (
    <div className="new-year-ornament" aria-hidden="true">
      <Branch side="left" />
      <Branch side="right" />
      <div className="ny-snow">
        {FLAKES.map((f, i) => (
          <svg
            key={i}
            className="ny-flake"
            style={{ left: `${f.left}%`, width: f.size, height: f.size, animationDelay: `${f.delay}s`, animationDuration: `${f.duration}s` } as CSSProperties}
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
            aria-hidden="true"
            focusable="false"
          >
            <path d={SNOWFLAKE} />
          </svg>
        ))}
      </div>
    </div>
  )
}
