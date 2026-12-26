/**
 * A question before something that cannot be taken back, or that puts away what is on screen: asked in the app's own
 * dialog (components/Ask) in place of the browser's box. Nothing goes on until it is answered; Escape, a press outside,
 * the cross and another question coming up all answer no.
 */
import { createSignal } from 'solid-js';

export interface Question {
  text: string;
  /** What the button that goes ahead says. */
  yes: string;
  /** It deletes or forgets: that button in the warning colour. */
  danger?: boolean;
  /** A line to write, begun with this: the answer is what it says. */
  field?: string;
  answer(said: string | null): void;
}

const [asked, setAsked] = createSignal<Question | null>(null);
export { asked };

const put = (q: Omit<Question, 'answer'>): Promise<string | null> =>
  new Promise((done) => {
    asked()?.answer(null);
    const question: Question = {
      ...q,
      answer: (said) => {
        if (asked() === question) setAsked(null);
        done(said);
      },
    };
    setAsked(question);
  });

/** True only when the button that goes ahead was pressed. */
export const ask = (text: string, yes: string, danger = false): Promise<boolean> => put({ text, yes, danger }).then((said) => said !== null);
/** A name for something: what was written, or null. */
export const askName = (text: string, field: string, yes: string): Promise<string | null> => put({ text, yes, field });
