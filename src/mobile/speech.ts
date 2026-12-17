// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Speaking instead of typing on the phone: Android's own speech recognizer, through
// MainActivity.kt. No AI and no data to an AI; Android may use the network itself
// unless its offline speech pack is installed.

declare global {
  interface Window {
    MindbenchSpeech?: { listen(language: string): void };
    mindbenchHeard?: (text: string, error: string) => void;
  }
}

/** True in the Android app. */
export const canListen = (): boolean => typeof window !== "undefined" && !!window.MindbenchSpeech;

/** What was said ("" when nothing or cancelled); throws "no-recognizer" when the
 *  phone has no speech recognizer. `language`: e.g. "nl-NL". */
export function listen(language: string): Promise<string> {
  const speech = window.MindbenchSpeech;
  if (!speech) return Promise.reject(new Error("no-recognizer"));
  return new Promise((resolve, reject) => {
    window.mindbenchHeard = (text, error) => {
      window.mindbenchHeard = undefined;
      if (error === "no-recognizer") reject(new Error(error));
      else resolve(text);
    };
    speech.listen(language);
  });
}
