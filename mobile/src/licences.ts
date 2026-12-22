export type Licensed = {
  name: string;
  version: string | null;
  licence: string;
  url: string | null;
  /** Shipped only in the app of this system. */
  system?: 'ios' | 'android';
  /** Each of its licences: the copyright lines above a text, by its place in `texts`. */
  texts: { by: string[]; text: number }[];
};

type Licences = { groups: { title: string | null; items: Licensed[] }[]; texts: string[] };

/** The licences of everything the app ships, which `scripts/mobile-licences.mjs` writes. They are long, so they load only when their screen asks. */
export const licences = (): Licences => require('./licences.json');
