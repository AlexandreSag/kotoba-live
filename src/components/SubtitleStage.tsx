import type { CSSProperties } from "react";
import { buildSubtitleCss } from "../lib/subtitle";
import type { FontChoice, SubtitleStyle } from "../lib/types";

export interface SubtitleCueText {
  original: string;
  translation: string | null;
}

/**
 * Renders a bilingual subtitle cue with the exact visual style shared by the live overlay,
 * the settings preview and the editor preview.
 */
export function SubtitleStage({
  style,
  fonts,
  cue,
  scale = 1,
  className,
  stageStyle,
}: {
  style: SubtitleStyle;
  fonts: FontChoice[];
  cue: SubtitleCueText;
  scale?: number;
  className?: string;
  stageStyle?: CSSProperties;
}) {
  const css = buildSubtitleCss(style, fonts, scale);
  const wantsTranslation = style.showTranslation && Boolean(cue.translation);
  const showOriginal = style.showOriginal || !wantsTranslation;

  const originalEl = showOriginal ? (
    <div key="original" style={css.original}>
      {cue.original}
    </div>
  ) : null;
  const translationEl = wantsTranslation ? (
    <div key="translation" style={css.translation}>
      {cue.translation}
    </div>
  ) : null;

  return (
    <div className={className} style={{ ...css.stage, ...stageStyle }}>
      <div style={css.box}>
        {style.translationFirst ? (
          <>
            {translationEl}
            {originalEl}
          </>
        ) : (
          <>
            {originalEl}
            {translationEl}
          </>
        )}
      </div>
    </div>
  );
}
