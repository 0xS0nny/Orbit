<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
  <title>Orbit</title>
  <desc>Orbit's mark on its own: a planet, its ring broken where the moon passes, and the moon, with a hard shadow.</desc>
  <defs>
    <linearGradient id="main" gradientUnits="userSpaceOnUse" x1="2" y1="2" x2="22" y2="22">
      <stop stop-color="{{ icon_main }}"/>
      <stop offset="1" stop-color="{{ icon_main_end }}"/>
    </linearGradient>
    <g id="logo">
      <path d="M20.954 10.136A10 4.6 -25 1 1 16.183 6.101" fill="none" stroke-width="2.3" stroke-linecap="round"/>
      <circle cx="12" cy="12" r="3.5" stroke="none"/>
      <circle cx="19.851604" cy="6.6028004" r="2.5" stroke="none"/>
    </g>
  </defs>
  <g transform="translate(256 256) scale(18) translate(-12 -12)">
    <use href="#logo" fill="{{ icon_shadow }}" stroke="{{ icon_shadow }}" transform="translate(0 0.45)"/>
    <use href="#logo" fill="url(#main)" stroke="url(#main)"/>
  </g>
</svg>
