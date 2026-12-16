/**
 * Draws a story (1080x1920) or a post (its own size) to a PNG on the device: the story's HTML goes into an SVG
 * <foreignObject> with the fonts inlined, the SVG is drawn to a canvas, the canvas becomes a PNG.
 * WebKit (the iPhone and Mac webviews) keeps the canvas readable for this.
 */
import display from "./fonts/bricolage-wdth.woff2?inline";
import sans400 from "./fonts/inter-400.woff2?inline";
import sans400i from "./fonts/inter-400-italic.woff2?inline";
import sans500 from "./fonts/inter-500.woff2?inline";
import sans600 from "./fonts/inter-600.woff2?inline";
import mono400 from "./fonts/mono-400.woff2?inline";
import mono500 from "./fonts/mono-500.woff2?inline";
import mono600 from "./fonts/mono-600.woff2?inline";

const face = (family: string, src: string, weight: string, style = "normal") =>
  `@font-face{font-family:"${family}";src:url(${src}) format("woff2");font-weight:${weight};font-style:${style};font-display:block}`;

/** Bundled fonts under their own names, so they never mix with the app's. */
export const FONT_CSS = [
  face("MDS Display", display, "200 800"),
  face("MDS Sans", sans400, "400"),
  face("MDS Sans", sans400i, "400", "italic"),
  face("MDS Sans", sans500, "500"),
  face("MDS Sans", sans600, "600"),
  face("MDS Mono", mono400, "400"),
  face("MDS Mono", mono500, "500"),
  face("MDS Mono", mono600, "600"),
].join("");

/** The story frame, as in the design: 1080x1920 (a post sets its own size inline), its own type and defaults. */
export const STORY_CSS = `.mds-story{position:absolute;left:0;top:0;width:1080px;height:1920px;overflow:hidden;
--display:"MDS Display",ui-sans-serif,system-ui,sans-serif;--sans:"MDS Sans",ui-sans-serif,system-ui,sans-serif;--mono:"MDS Mono",ui-monospace,Menlo,monospace;
font-family:var(--sans);font-size:16px;font-weight:400;line-height:normal;letter-spacing:normal;text-align:left;color:#ececea;
-webkit-font-smoothing:antialiased;text-rendering:geometricPrecision}
.mds-story,.mds-story *{box-sizing:content-box}
.mds-story svg{overflow:hidden}`;

/** Puts the fonts and story styles on the page once, for the live previews. */
export function installStoryStyles() {
  if (document.getElementById("mds-style")) return;
  const s = document.createElement("style");
  s.id = "mds-style";
  s.textContent = FONT_CSS + STORY_CSS;
  document.head.appendChild(s);
}

function load(src: string) {
  return new Promise<HTMLImageElement>((ok, fail) => {
    const img = new Image();
    img.onload = () => ok(img);
    img.onerror = () => fail(new Error("The story image could not be drawn."));
    img.src = src;
  });
}

/** The story as a PNG, base64 without the data: prefix. */
export async function storyPng(html: string, w = 1080, h = 1920): Promise<string> {
  const holder = document.createElement("div");
  holder.innerHTML = html;
  const story = holder.firstElementChild;
  if (!story) throw new Error("Nothing to draw.");
  const xhtml = new XMLSerializer().serializeToString(story);
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">` +
    `<foreignObject x="0" y="0" width="${w}" height="${h}">` +
    `<div xmlns="http://www.w3.org/1999/xhtml" style="position:relative;width:${w}px;height:${h}px;overflow:hidden">` +
    `<style>${FONT_CSS}${STORY_CSS}</style>${xhtml}</div></foreignObject></svg>`;
  const src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg);
  // WebKit loads fonts inside an SVG image on its own schedule: draw once to warm them up, then
  // draw again after a beat, from a fresh image.
  await load(src);
  await new Promise((r) => setTimeout(r, 250));
  const img = await load(src);
  await new Promise((r) => setTimeout(r, 50));
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("No canvas on this device.");
  ctx.drawImage(img, 0, 0, w, h);
  return canvas.toDataURL("image/png").replace(/^data:image\/png;base64,/, "");
}
