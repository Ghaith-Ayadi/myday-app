/** The Share button on the day view; the picker (and its fonts) load only when it is opened. */
import { lazy, Suspense, useState } from "react";

const ShareStory = lazy(() => import("./ShareStory"));

export function ShareButton({ date, platform, className, label }: { date: string; platform: "ios" | "mac"; className?: string; label?: string }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button className={className} onClick={() => setOpen(true)} aria-label="Share your day" title="Share your day as a story">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M12 15V3M7.5 7.5 12 3l4.5 4.5" />
          <path d="M8 10.5H6.5A1.5 1.5 0 0 0 5 12v7.5A1.5 1.5 0 0 0 6.5 21h11a1.5 1.5 0 0 0 1.5-1.5V12a1.5 1.5 0 0 0-1.5-1.5H16" />
        </svg>
        {label}
      </button>
      {open && (
        <Suspense fallback={null}>
          <ShareStory date={date} platform={platform} onClose={() => setOpen(false)} />
        </Suspense>
      )}
    </>
  );
}
