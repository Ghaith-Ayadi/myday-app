import { THIS_MAC } from "../platform";
import { useEffect, useRef, useState } from "react";
import { md, type Card } from "./api";
import { cardTitle, errText } from "./ui";

/** A tiny faint mark after titles the batch model wrote. */
export function AiMark({ card }: { card: Card }) {
  return card.name_source === "ai" ? (
    <span className="m-aimark" title={`Named automatically, on ${THIS_MAC}`}>
      ai
    </span>
  ) : null;
}

/**
 * A session title you can rename: the pencil or a double-click edits it in place, Enter saves,
 * Esc cancels; "Reset to automatic" when you named it yourself.
 */
export function CardTitle({ card, onSaved, big, tapToEdit }: { card: Card; onSaved: () => void; big?: boolean; tapToEdit?: boolean }) {
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(cardTitle(card));
  const [err, setErr] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!editing) setText(cardTitle(card));
  }, [card.name, editing]);
  useEffect(() => {
    if (editing) input.current?.select();
  }, [editing]);
  const save = async (name: string) => {
    setErr(null);
    try {
      await md.renameCard(card.start, card.end, name);
      setEditing(false);
      onSaved();
    } catch (e) {
      setErr(errText(e));
    }
  };
  if (editing)
    return (
      <span className="m-title-edit">
        <input
          ref={input}
          className={`m-input ${big ? "big" : ""}`}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onClick={(e) => e.stopPropagation()}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === "Enter") save(text.trim() === cardTitle(card) ? cardTitle(card) : text.trim());
            else if (e.key === "Escape") {
              e.preventDefault();
              setEditing(false);
            }
          }}
          aria-label="Session name"
        />
        <button className="m-btn sm primary" onClick={(e) => (e.stopPropagation(), save(text.trim()))}>
          Save
        </button>
        {err && <span className="m-err">{err}</span>}
      </span>
    );
  return (
    <span className="m-title">
      <span
        onDoubleClick={(e) => {
          e.stopPropagation();
          setEditing(true);
        }}
        onClick={tapToEdit ? () => setEditing(true) : undefined}
        role={tapToEdit ? "button" : undefined}
        title={tapToEdit ? "Tap to rename" : "Double-click to rename"}
      >
        {cardTitle(card)}
      </span>
      <AiMark card={card} />
      {!tapToEdit && (
        <span
          role="button"
          tabIndex={0}
          className="m-pencil"
          aria-label="Rename"
          title="Rename"
          onClick={(e) => {
            e.stopPropagation();
            setEditing(true);
          }}
          onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.stopPropagation(), e.preventDefault(), setEditing(true))}
        >
          ✎
        </span>
      )}
      {card.name_source === "user" && (
        <span
          role="button"
          tabIndex={0}
          className="m-reset"
          onClick={(e) => {
            e.stopPropagation();
            save("");
          }}
          onKeyDown={(e) => e.key === "Enter" && (e.stopPropagation(), save(""))}
        >
          Reset to automatic
        </span>
      )}
    </span>
  );
}
