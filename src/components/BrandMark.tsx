/** Kotoba Live monogram: a speech bubble carrying the character 言 ("word"). */
export function BrandMark({ size = 24 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M4 6.6C4 5.16 5.16 4 6.6 4h10.8C18.84 4 20 5.16 20 6.6v7.8c0 1.44-1.16 2.6-2.6 2.6h-5.9l-4.15 3.12c-.66.5-1.6.02-1.6-.8V17h-.15C5.16 17 4 15.84 4 14.4V6.6Z"
        fill="currentColor"
        fillOpacity="0.16"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinejoin="round"
      />
      <text
        x="12"
        y="14.4"
        textAnchor="middle"
        fontSize="10.5"
        fontWeight="700"
        fontFamily="'Noto Sans CJK JP', 'Yu Gothic', 'Hiragino Sans', sans-serif"
        fill="currentColor"
      >
        言
      </text>
    </svg>
  );
}
