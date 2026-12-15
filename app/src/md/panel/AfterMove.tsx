/** Right after a move: should it always be so? Then "Rule saved", with Undo. */
import { useState } from "react";
import { md } from "../api";
import { RuleStep } from "./RuleStep";
import type { Moved } from "./usePanel";
import type { Scope } from "./model";

export function AfterMove({
  m,
  labelText,
  scopes,
  subject,
  mobile,
  startStep = false,
  onRule,
  onOnce,
  onUndo,
}: {
  m: Moved;
  labelText: string;
  scopes: Scope[];
  /** What the rule is about, in words, when there are no scopes to pick (the phone asks the Mac). */
  subject: string;
  mobile: boolean;
  /** Open on the rule step: "Every time" was on in the menu and the scope is ambiguous. */
  startStep?: boolean;
  onRule: (scope: Scope | null, subject: string) => void;
  onOnce: () => void;
  onUndo: () => void;
}) {
  const [step, setStep] = useState(startStep);
  if (m.rule)
    return (
      <div className="sp-card" role="status">
        <p>
          Rule {mobile ? "sent to your Mac" : "saved"}: <b>{m.rule.subject}</b> is always <b>{labelText}</b>.
        </p>
        {!mobile && (
          <div className="sp-acts">
            <button className="sp-btn" onClick={() => void md.openDayView("settings/rules")}>
              See my rules
            </button>
            {m.rule.id && (
              <button className="sp-btn ghost" onClick={onUndo}>
                Undo
              </button>
            )}
          </div>
        )}
      </div>
    );
  if (m.once) return null;
  const about = scopes[0]?.subject ?? (mobile ? subject : null);
  if (!about) return null;
  if (step) return <RuleStep scopes={scopes} labelText={labelText} onCancel={() => setStep(false)} onSave={(s) => onRule(s, s.subject)} />;
  return (
    <div className="sp-card">
      <p>
        Should <b>{about}</b> always count as <b>{labelText}</b>?
      </p>
      <div className="sp-acts">
        <button className="sp-btn primary" disabled={m.saving} onClick={() => (scopes.length > 1 ? setStep(true) : onRule(scopes[0] ?? null, about))}>
          Make it a rule
        </button>
        <button className="sp-btn ghost" onClick={onOnce}>
          Just this once
        </button>
      </div>
    </div>
  );
}
