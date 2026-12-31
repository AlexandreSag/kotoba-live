import minimalLight from "../assets/brand/fuji-caption-minimal-light.svg";
import minimalDark from "../assets/brand/fuji-caption-minimal-dark.svg";
import originalLight from "../assets/brand/fuji-caption-original-light.svg";
import originalDark from "../assets/brand/fuji-caption-original-dark.svg";

export type BrandMarkVariant = "minimal" | "original";

const SOURCES: Record<BrandMarkVariant, { light: string; dark: string }> = {
  minimal: { light: minimalLight, dark: minimalDark },
  original: { light: originalLight, dark: originalDark },
};

/**
 * Kotoba Live "Fuji Caption" mark: a rising vermilion sun behind Mount Fuji with
 * two overlapping bilingual caption cards. Every surface uses this same tile —
 * the app icon, the splash screen (`original`, with 日本語 / English lettering)
 * and the title bar (`minimal`, without lettering so it stays crisp at 24 px).
 * Both themes ship as artwork; `.brand-mark` in layout.css swaps them with the
 * resolved `data-theme` on the document root.
 */
export function BrandMark({
  size = 24,
  variant = "minimal",
  className,
}: {
  size?: number;
  variant?: BrandMarkVariant;
  className?: string;
}) {
  const pair = SOURCES[variant];
  return (
    <span
      className={className ? `brand-mark ${className}` : "brand-mark"}
      style={{ width: size, height: size }}
      aria-hidden="true"
    >
      <img className="brand-mark-light" src={pair.light} alt="" width={size} height={size} draggable={false} />
      <img className="brand-mark-dark" src={pair.dark} alt="" width={size} height={size} draggable={false} />
    </span>
  );
}
