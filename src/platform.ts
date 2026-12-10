/** The desktop system MyDay runs on. WebView2 on Windows says "Windows" in its user agent. */
export const isWindows = typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);

/** What MyDay reads on Windows, said once wherever sources are shown. */
export const WINDOWS_NOTE =
  "On Windows there is nothing to allow: MyDay reads the app and window in front, the browser's address, calls (which app has the microphone, never the audio) and a screenshot every 10 s read by the OCR built into Windows. Screen Time and the iPhone app's data come from Apple, so they need a Mac.";

