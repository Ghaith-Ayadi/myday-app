/**
 * One frame of the onboarding review page (`?flowframe&...`): the real Mac or iPhone onboarding,
 * staged on the preview data in a sandbox. Every command answers from the preview here, also inside
 * the app, so a frame never changes real settings, permissions or pairing.
 */
import { useEffect, useState } from "react";
import { sandboxApi, type PermissionKind, type Permissions, type PhoneState } from "../api";
import { stage } from "../preview";
import Onboarding, { PERMS } from "../Onboarding";
import PhoneOnboarding, { needsOnboarding } from "../phone/PhoneOnboarding";
import PhoneHome from "../phone/PhoneHome";
import { MAC_NAME, wearables, type FrameParams, type Health, type Wear } from "./model";

const q = new URLSearchParams(location.search);
const ui = (q.get("ui") ?? "mac") as FrameParams["ui"];
const health = (q.get("h") ?? "granted") as Health;
const wear = (q.get("w") ?? "none") as Wear;
const st = q.get("st");
const pi = q.get("pi") == null ? null : Number(q.get("pi"));
const clicks = (q.get("clicks") ?? "").split("|").filter(Boolean);
const phonePaired = q.has("pp");

/** The permission kinds as SetupState names them. */
const PERM_FIELD: Record<PermissionKind, Exclude<keyof Permissions, "automation_denied">> = { automation: "automation_asked", screen_recording: "screen_recording", accessibility: "accessibility", full_disk_access: "full_disk_access" };

sandboxApi();
// A screen that focuses a button (autoFocus) must not scroll the review page around it.
{
  const focus = HTMLElement.prototype.focus;
  HTMLElement.prototype.focus = function (o?: FocusOptions) {
    focus.call(this, { ...o, preventScroll: true });
  };
}
{
  const settings: Record<string, string> = {};
  const perms: Partial<Permissions> = {};
  if (st) {
    settings.onboarding_step = st;
    if (st === "perms" && pi != null) {
      // The cards before the one in front were allowed.
      const done: Record<string, string> = {};
      PERMS.slice(0, pi).forEach((p) => {
        if (p.kind === "iphone") return;
        done[p.kind] = "done";
        perms[PERM_FIELD[p.kind]] = true;
      });
      settings.onboarding_perms = JSON.stringify(done);
    }
  }
  if (ui !== "mac" && ui !== "needs") settings.phone_onboarding = ui === "phone-home" ? "done" : "";
  const phone: Partial<PhoneState> = {
    health,
    location: "unknown",
    paired: phonePaired,
    mac_name: phonePaired ? MAC_NAME : null,
    fingerprint: phonePaired ? "7F3A 19C2 8B04" : null,
    peers: phonePaired ? [MAC_NAME] : [],
    last_sync: phonePaired ? Date.now() : null,
  };
  stage({ settings, perms, phone, wearables: wearables(wear), phonePaired: q.has("mp") });
}

/** Presses each label's button as soon as it shows (up to 6 s each), then marks the frame ready. */
let pressed = false;
async function press(labels: string[]) {
  // Once per frame: StrictMode runs effects twice in development.
  if (pressed) return;
  pressed = true;
  const name = (x: HTMLButtonElement) => (x.textContent ?? "").replace(/[→›‹]/g, "").trim();
  for (const label of labels) {
    const t0 = Date.now();
    for (;;) {
      const open = [...document.querySelectorAll("button")].filter((x) => !x.disabled);
      const b = open.find((x) => name(x) === label) ?? open.find((x) => name(x).startsWith(label));
      if (b) {
        b.click();
        break;
      }
      if (Date.now() - t0 > 6000) break;
      await new Promise((r) => setTimeout(r, 100));
    }
    await new Promise((r) => setTimeout(r, 350));
  }
  document.body.dataset.flowReady = "1";
}

export default function FlowFrame() {
  const [home, setHome] = useState(ui === "phone-home");
  useEffect(() => {
    document.documentElement.classList.add("m-page");
    if (ui === "needs") needsOnboarding().then((n) => (document.body.dataset.needs = String(n), (document.body.dataset.flowReady = "1")));
    else press(clicks);
  }, []);
  if (ui === "needs") return null;
  if (ui === "mac") return <Onboarding />;
  if (home) return <PhoneHome />;
  return <PhoneOnboarding start={(q.get("start") ?? "hi") as "hi"} onDone={() => setHome(true)} />;
}
