/**
 * Where a shared day points people, and who it tags. One place, so a new handle is one edit.
 * Nothing here carries the person's numbers: the caption is about MyDay, the picture is theirs.
 * Same handles as trymyday.com/share.
 */

export type Network = "x" | "linkedin" | "instagram" | "reddit" | "other";

/** Real accounts only (checked Dec 11 2026): MyDay has no X or LinkedIn page yet, so those tag Ayadi. */
export const HANDLES = {
  x: "@ayadi_ghaith",
  instagram: "@trymyday",
  linkedin: "Ayadi Ghaith", // LinkedIn can't tag from a link: people type @ and pick him
  hashtag: "#trymyday",
} as const;

/** The site with a ref tag per network, so PostHog can tell which shares bring people. */
export const shareLink = (n: Network) => `https://trymyday.com/?ref=share-${n === "linkedin" ? "li" : n === "instagram" ? "ig" : n === "reddit" ? "rd" : n}`;

/** The default words (Ayadi's Dec 13 messaging: never "on its own"; lead with the 24 hours and work, play, move, sleep, TV; no step counter line), no numbers from the day, no app or project names. */
export function caption(n: Network): string {
  const lines = ["How did I spend the last 24 hours? MyDay sorted them into work, play, move, sleep and TV, without me manually tracking time."];
  if (n === "x") return [...lines, `Made by ${HANDLES.x} ${HANDLES.hashtag}`, shareLink("x")].join("\n\n");
  // Instagram captions don't link, so the plain domain and the tag do the work.
  if (n === "instagram") return [...lines, `${HANDLES.instagram} ${HANDLES.hashtag}`, "trymyday.com"].join("\n\n");
  if (n === "linkedin") return [...lines, `Free on Mac and iPhone, and private: my day never leaves my devices. ${HANDLES.hashtag}`, shareLink("linkedin")].join("\n\n");
  // Reddit has no tags: the title says it, the words go in the first comment.
  if (n === "reddit") return [REDDIT_TITLE, "It sorts my 24 hours into work, play, move, sleep and TV. It runs on my Mac and iPhone without me manually tracking time, and my day never leaves my devices.", shareLink("reddit")].join("\n\n");
  return [...lines, shareLink("other")].join("\n\n");
}

export const REDDIT_TITLE = "I didn't log a thing, and MyDay still knows where my 24 hours went";

/** A composer with the words in; the picture is attached by the person (web composers can't take one). */
export function composeUrl(n: "x" | "linkedin" | "reddit", text: string): string {
  if (n === "reddit") return `https://www.reddit.com/submit?type=IMAGE&title=${encodeURIComponent(text.split("\n")[0] || REDDIT_TITLE)}`;
  return n === "x" ? `https://x.com/intent/post?text=${encodeURIComponent(text)}` : `https://www.linkedin.com/feed/?shareActive=true&text=${encodeURIComponent(text)}`;
}
