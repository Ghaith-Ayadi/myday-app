import type { Answer, CategoryDef, ContribCtx, ProjectInfo, Verdict } from "./api";
import { catName } from "./ui";

export type DeckAnswer = {
  verdict: Verdict;
  category: string | null;
  project: string | null;
  note: string;
  /** People on top of the category (the P key); `category` and `project` are the category it goes on top of. */
  people?: boolean;
};

/** One answer of a card that is not "right or wrong" (a repo, an account, a link). */
export type DeckChoice = { id: string; label: string; category?: string; project?: string | null };

export type DeckData = {
  /** Changes with the card; resets what the card remembers. */
  id: string;
  when: string;
  /** "3 / 12". */
  count?: string;
  app: string;
  title: string | null;
  facts: { k: string; v: string }[];
  /** "Show more": the 30 minutes either side. */
  context?: ContribCtx[];
  /** What MyDay says; none means it has no answer yet. */
  guess: { category: string; project: string | null } | null;
  /** 0 to 1; left out for a question that is not a guess. */
  confidence?: number;
  /** "How it decided": a heading and a line. */
  source?: string;
  why?: string;
  /** The likeliest answers, so their projects come first in the picker. */
  options: Answer[];
  /** A card with its own choices instead of right or wrong: the line above them, the choices, which one → and ← mean, and a field for one not listed. */
  custom?: { says: string; choices: DeckChoice[]; right?: string; wrong?: string; input?: string };
};

export function answerText(a: { category: string; project: string | null }, cats: CategoryDef[]) {
  return a.project ? `${catName(a.category, cats)} · ${a.project}` : catName(a.category, cats);
}

/** The categories a window can be: exclusive ones, minus Sleep and Untracked. */
export function windowCats(cats: CategoryDef[]) {
  return cats.filter((c) => c.kind === "exclusive" && c.id !== "sleep" && c.id !== "untracked");
}

/** Projects to offer: the likeliest answers' first, then the rest. */
export function projectNames(projects: ProjectInfo[], options: Answer[]) {
  const live = projects.filter((p) => !p.archived).map((p) => p.name);
  const likely = options.map((o) => o.project).filter((p): p is string => !!p && live.includes(p));
  return [...new Set([...likely, ...live])];
}

