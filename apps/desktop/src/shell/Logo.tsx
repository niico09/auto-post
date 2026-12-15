export function Logo() {
  return (
    <div className="logo">
      <svg width="26" height="26" viewBox="0 0 26 26" aria-hidden="true">
        <defs>
          <linearGradient id="g-ember" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor="oklch(82% .14 65)" />
            <stop offset="1" stopColor="oklch(62% .2 38)" />
          </linearGradient>
        </defs>
        <rect width="26" height="26" rx="7" fill="url(#g-ember)" />
        <circle cx="8" cy="8.5" r="2.6" fill="oklch(19% .035 40)" />
        <circle cx="18" cy="17.5" r="2.6" fill="oklch(19% .035 40)" />
        <path d="M10.6 8.8c3.8.3 6 2.2 6.9 5.6" fill="none" stroke="oklch(19% .035 40)" strokeWidth="2" strokeLinecap="round" />
        <path d="M15.4 17.6c-3.8-.3-6-2.2-6.9-5.6" fill="none" stroke="oklch(19% .035 40)" strokeWidth="2" strokeLinecap="round" strokeDasharray="2 3" />
      </svg>
      <span>auto-post</span>
    </div>
  )
}
