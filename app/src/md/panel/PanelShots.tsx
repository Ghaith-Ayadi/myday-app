/** Screenshots in the panel (Mac only): a film strip with its count, opening the lightbox. */
import { THIS_MAC } from "../../platform";
import type { Shot } from "../api";
import { Thumb } from "../Shots";
import type { PEntry } from "./model";

/** An entry's own screenshots: its windows, while they were in front. */
export function shotsOf(shots: Shot[] | null, e: Pick<PEntry, "window_ids" | "first" | "last">): Shot[] {
  if (!shots?.length || !e.window_ids.length) return [];
  const ids = new Set(e.window_ids);
  return shots.filter((s) => s.window_id != null && ids.has(s.window_id) && s.at >= e.first && s.at <= e.last);
}

export function ShotStrip({ shots, onOpen, label = true }: { shots: Shot[]; onOpen: (i: number) => void; label?: boolean }) {
  if (!shots.length) return null;
  return (
    <div className="sp-shots">
      {label && (
        <div className="sp-shots-h">
          <span className="sp-shname">{shots.length} screenshots</span>
          <span className="sp-sec">Stay on {THIS_MAC}</span>
        </div>
      )}
      <div className="sp-film" role="list" aria-label={`${shots.length} screenshots`}>
        {shots.map((s, i) => (
          <Thumb key={s.path} shot={s} w={label ? 76 : 64} onOpen={() => onOpen(i)} />
        ))}
      </div>
    </div>
  );
}
