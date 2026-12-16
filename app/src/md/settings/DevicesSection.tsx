/** Settings › Devices and sync: the iPhone (with how fresh its Health and places are here), pairing,
 *  Android TV, sync, and the recovery phrase. */
import { THIS_MAC } from "../../platform";
import { useCallback, useEffect, useState } from "react";
import { Group, Row } from "../../Settings";
import { md, type Pairing, type PhoneFeed, type PhoneFreshness, type SyncStatus } from "../api";
import { AndroidTv } from "../Sources";
import { GuideChips } from "../phone/Wearables";
import { errText, useVisibleInterval } from "../ui";
import { ago, Blk } from "./sections";

const DAY = 86_400_000;

const FEEDS: Record<PhoneFeed["kind"], { label: string; what: string; staleAfter: number }> = {
  "health.sleep": { label: "Apple Health: sleep", what: "night", staleAfter: 1.5 * DAY },
  "health.workout": { label: "Apple Health: workouts", what: "workout", staleAfter: 0 },
  "health.steps": { label: "Apple Health: steps", what: "steps", staleAfter: 1 * DAY },
  "place.visit": { label: "Places", what: "place", staleAfter: 1 * DAY },
};

function when(ts: number) {
  const d = new Date(ts);
  const today = new Date();
  const yest = new Date(Date.now() - DAY);
  const time = d.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === today.toDateString()) return `today at ${time}`;
  if (d.toDateString() === yest.toDateString()) return `yesterday at ${time}`;
  return d.toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short" });
}

/** One line per kind of iPhone data: when the newest one is from, and whether that looks late. */
function Feed({ f }: { f: PhoneFeed }) {
  const meta = FEEDS[f.kind];
  const age = f.latest ? Date.now() - f.latest : null;
  // Workouts are not daily, so they are never "late"; the others are when nothing came for a while.
  const late = meta.staleAfter > 0 && (age === null || age > meta.staleAfter);
  const days = age !== null ? Math.floor(age / DAY) : null;
  const hint = f.latest ? `Newest ${meta.what}: ${when(f.latest)}. ${f.week} in the last 7 days.` : `Nothing has arrived yet.`;
  return (
    <Row label={meta.label} hint={hint}>
      <span className={`pill ${late ? "warn" : "ok"}`}>{late ? (days ? `${days} day${days === 1 ? "" : "s"} old` : "Missing") : "Up to date"}</span>
    </Row>
  );
}

/** Watches and rings reach MyDay through Apple Health on the iPhone: how to share one, per brand. */
function WearRow() {
  return (
    <Row
      label="Wear a watch or ring?"
      hint={
        <>
          Garmin, Whoop, Oura and the rest reach MyDay through Apple Health on your iPhone. Turn on sharing with Apple Health in the watch's own app. A guide for each:
          <GuideChips className="m-chip" />
        </>
      }
    />
  );
}

function IPhone() {
  const [fresh, setFresh] = useState<PhoneFreshness | null>(null);
  const [asked, setAsked] = useState<string | null>(null);
  const load = useCallback(() => {
    md.phoneFreshness()
      .then(setFresh)
      .catch(() => undefined);
  }, []);
  useEffect(load, [load]);
  useVisibleInterval(load, 30_000, [load]);
  if (!fresh) return null;
  if (fresh.phones.length === 0)
    return (
      <Group title="iPhone" note="The iPhone adds sleep, workouts and steps from Apple Health. Pair it below.">
        <Row label="No iPhone paired yet" hint="Install MyDay on the iPhone, open Setup, then Pair with Mac." />
        <WearRow />
      </Group>
    );
  return (
    <Group title="iPhone" note={asked ?? "Health data arrives when the iPhone app opens or refreshes in the background. Fix a wrong night in the Health app."}>
      {fresh.phones.map((p) => (
        <Row key={p.id} label={p.name} hint={`Paired · last heard from ${ago(p.last_seen)}`} />
      ))}
      {/* Places is pulled until it is reworked (8 Dec), so its feed isn't listed. */}
      {fresh.feeds.filter((f) => f.kind !== "place.visit").map((f) => (
        <Feed key={f.kind} f={f} />
      ))}
      <WearRow />
      <Row label="Missing something?" hint="Asks the iPhone to read the past week of Apple Health again and send all of it. It does so the next time it syncs.">
        <button
          className="btn"
          onClick={async () => {
            try {
              await md.askPhoneResend();
              setAsked("Asked. Open MyDay on the iPhone to send it now.");
            } catch (e) {
              setAsked(errText(e));
            }
          }}
        >
          Ask iPhone to resend
        </button>
      </Row>
    </Group>
  );
}

function Pair() {
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    md.pairing()
      .then(setPairing)
      .catch(() => undefined);
  }, []);
  if (!pairing) return null;
  return (
    <Group>
      <Row label="Pair an iPhone" hint="Open MyDay on the iPhone, tap Open the camera (or Setup, Pair with your Mac), and scan the code.">
        <button className="btn ghost" onClick={() => setOpen(!open)}>
          {open ? "Hide code" : "Show code"}
        </button>
      </Row>
      {open && (
        <div className="m-set-pair">
          <div className="m-qr" aria-label="Pairing QR code" dangerouslySetInnerHTML={{ __html: pairing.qr_svg }} />
          <div className="grow-hint">
            Check that the iPhone shows the same fingerprint:
            <div className="m-mono m-set-fp">{pairing.fingerprint}</div>
          </div>
        </div>
      )}
    </Group>
  );
}

function Sync() {
  const [sync, setSync] = useState<SyncStatus | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const load = useCallback(() => {
    md.syncStatus()
      .then(setSync)
      .catch(() => undefined);
  }, []);
  useEffect(load, [load]);
  useVisibleInterval(load, 5000, [load]);
  if (!sync) return null;
  return (
    <Group title="Sync" note={sync.last_error ?? msg ?? "Files are encrypted by MyDay with a key only your devices hold. Screenshots never leave this computer."}>
      <Row label="Same Wi-Fi" hint={sync.lan_port ? `Devices on your network sync directly, port ${sync.lan_port}.` : `Opens once a device is paired. Until then ${THIS_MAC} listens on no port.`}>
        <span className={`pill ${sync.lan_port ? "ok" : ""}`}>{sync.lan_port ? "On" : "Off"}</span>
      </Row>
      <Row label="Last sync" hint={`${ago(sync.last_sync)} · ${sync.sent_files.toLocaleString("en-GB")} files sent, ${sync.received_files.toLocaleString("en-GB")} received${sync.peers.length ? ` · with ${sync.peers.join(", ")}` : ""}`}>
        <button
          className="btn ghost"
          onClick={() =>
            md
              .syncNow()
              .then(() => setMsg("Syncing now."))
              .then(load)
          }
        >
          Sync now
        </button>
      </Row>
    </Group>
  );
}

function Recovery() {
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [show, setShow] = useState(false);
  const [restore, setRestore] = useState("");
  const [msg, setMsg] = useState<string | null>(null);
  const [resetting, setResetting] = useState(false);
  useEffect(() => {
    md.pairing()
      .then(setPairing)
      .catch(() => undefined);
  }, []);
  return (
    <Group title="Recovery phrase" note={msg ?? "The key to your synced data. Write it down: without it a reinstalled computer cannot read your history."}>
      <Row label="Your phrase" hint={show && pairing ? <span className="m-phrase">{pairing.phrase}</span> : "Twelve words, hidden."}>
        <button className="btn ghost" disabled={!pairing} onClick={() => setShow(!show)}>
          {show ? "Hide" : "Show"}
        </button>
      </Row>
      <Row label="Restore from a phrase" hint="To join another computer's data, or after a reinstall.">
        <input className="field" placeholder="twelve words" value={restore} onChange={(e) => setRestore(e.target.value)} aria-label="Recovery phrase" />
        <button
          className="btn"
          disabled={restore.trim().split(/\s+/).length < 12}
          onClick={async () => {
            try {
              const fp = await md.restorePhrase(restore.trim());
              setRestore("");
              setMsg(`Restored. Fingerprint ${fp}.`);
              md.pairing().then(setPairing);
            } catch (e) {
              setMsg(errText(e));
            }
          }}
        >
          Restore
        </button>
      </Row>
      <Row label="Reset the sync key" hint="For a lost or sold device. Makes a new key, so a device that holds the old one can read nothing new. Your phrase changes, MyDay restarts, and every device you keep has to be paired again.">
        {resetting ? (
          <>
            <button
              className="btn"
              onClick={async () => {
                try {
                  const fp = await md.resetSyncKey();
                  setShow(false);
                  setMsg(`New key made, fingerprint ${fp}. MyDay restarts now; then pair your devices again.`);
                } catch (e) {
                  setMsg(errText(e));
                }
                setResetting(false);
              }}
            >
              Reset and restart
            </button>
            <button className="btn ghost" onClick={() => setResetting(false)}>
              Cancel
            </button>
          </>
        ) : (
          <button className="btn ghost" onClick={() => setResetting(true)}>
            Reset…
          </button>
        )}
      </Row>
    </Group>
  );
}

export function DevicesSection() {
  return (
    <>
      <Blk>
        <IPhone />
      </Blk>
      <Blk>
        <Pair />
      </Blk>
      <Blk>
        <div className="m-set-card">
          <AndroidTv />
        </div>
      </Blk>
      <Blk>
        <Sync />
      </Blk>
      <Blk>
        <Recovery />
      </Blk>
    </>
  );
}
