/** Which time a new rule should match, when more than one answer makes sense. */
import { useState } from "react";
import type { Scope } from "./model";

export function RuleStep({ scopes, labelText, onSave, onCancel }: { scopes: Scope[]; labelText: string; onSave: (s: Scope) => void; onCancel: () => void }) {
  const [pick, setPick] = useState(0);
  return (
    <form
      className="sp-rule"
      aria-label="New rule"
      onSubmit={(e) => {
        e.preventDefault();
        onSave(scopes[pick]);
      }}
    >
      <div className="sp-lab">New rule</div>
      <p style={{ marginTop: 4 }}>
        Always count this as <b>{labelText}</b>:
      </p>
      <fieldset>
        <legend className="sp-sr">
          What the rule matches
        </legend>
        {scopes.map((s, i) => (
          <label className="sp-radio" key={s.key}>
            <input type="radio" name="sp-scope" checked={pick === i} onChange={() => setPick(i)} />
            <span>{s.label}</span>
            <span className="sp-sec">{s.hint}</span>
          </label>
        ))}
      </fieldset>
      <p className="sp-sec" style={{ marginTop: 8 }}>
        Your own changes still win over rules.
      </p>
      <div className="sp-acts">
        <button type="button" className="sp-btn ghost" onClick={onCancel}>
          Cancel
        </button>
        <button type="submit" className="sp-btn primary">
          Save rule
        </button>
      </div>
    </form>
  );
}
