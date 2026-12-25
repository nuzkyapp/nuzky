import { create } from 'zustand';

import { call, message, useEngine } from './engine';

/** Names the user saved so recognition spells them their way, oldest first; null until read. */
export const useNames = create<{ names: string[] | null }>(() => ({ names: null }));

/** Runs a change of the names; resolves to them, or to null when it failed, which it then says. */
async function change(method: string, args: object = {}) {
  try {
    const names = await call<string[]>(method, args);
    useNames.setState({ names });
    return names;
  } catch (e) {
    const why = message(e);
    useEngine.setState({ error: `${why[0].toUpperCase()}${why.slice(1).replace(/\.$/, '')}.` });
    return null;
  }
}

export const loadNames = () => change('names');
export const renameName = (from: string, to: string) => change('renameName', { from, to });
export const deleteName = (name: string) => change('deleteName', { name });

/** Saves a name; resolves to it as it was saved, or to null. */
export const saveName = async (name: string) => (await change('saveName', { name }))?.at(-1) ?? null;
