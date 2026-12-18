/// <reference lib="deno.ns" />
/** "My colours": the reader's saved colours, shared by every colour picker and kept in the workspace. */
import { assertEquals } from 'jsr:@std/assert@1';
import { addSavedColour, colourKey, MAX_SAVED_COLOURS, readSavedColours, removeSavedColour } from './saved-colours.ts';
import { indiaWorkspace, validate } from '../workspace/model.ts';
import { merge3 } from '../workspace/desktops.ts';

Deno.test('a colour is kept as #rrggbb in lower case, its opacity left to the setting', () => {
  assertEquals(colourKey('#F23645'), '#f23645');
  assertEquals(colourKey('f23645'), '#f23645');
  assertEquals(colourKey('#abc'), '#aabbcc');
  assertEquals(colourKey('#2962ff80'), '#2962ff');
  for (const bad of ['', '#12', '#12345', 'red', '#gggggg', 'rgb(1,2,3)', null, 42]) assertEquals(colourKey(bad), null, String(bad));
});

Deno.test('a colour added goes first; one already saved, in any case, moves to the front and is not doubled', () => {
  let list: string[] = [];
  list = addSavedColour(list, '#f23645');
  list = addSavedColour(list, '#2962FF');
  assertEquals(list, ['#2962ff', '#f23645']);
  list = addSavedColour(list, '#F23645');
  assertEquals(list, ['#f23645', '#2962ff'], 'moved, not added twice');
  list = addSavedColour(list, '#2962ff66');
  assertEquals(list, ['#2962ff', '#f23645'], 'the same colour at another opacity is the same swatch');
  assertEquals(addSavedColour(list, 'not a colour'), list, 'nothing that is not a colour');
});

Deno.test('a colour removed goes, matched in any case; the rest keep their order', () => {
  const list = ['#111111', '#2962ff', '#f23645'];
  assertEquals(removeSavedColour(list, '#2962FF'), ['#111111', '#f23645']);
  assertEquals(removeSavedColour(list, '#999999'), list, 'one not saved changes nothing');
  assertEquals(removeSavedColour(list, 'nope'), list);
});

Deno.test(`at most ${MAX_SAVED_COLOURS} are kept: past it the oldest goes`, () => {
  let list: string[] = [];
  for (let i = 0; i < MAX_SAVED_COLOURS + 5; i++) list = addSavedColour(list, `#0000${i.toString(16).padStart(2, '0')}`);
  assertEquals(list.length, MAX_SAVED_COLOURS);
  assertEquals(list[0], `#0000${(MAX_SAVED_COLOURS + 4).toString(16)}`, 'the newest first');
  assertEquals(list.includes('#000000'), false, 'the oldest gone');
  assertEquals(list.at(-1), '#000005');
});

Deno.test('a stored list is read back clean: colours alone, once each, at most the cap', () => {
  assertEquals(readSavedColours(['#F23645', 'junk', 7, '#f23645', '#abc', null]), ['#f23645', '#aabbcc']);
  assertEquals(readSavedColours('#f23645'), []);
  assertEquals(readSavedColours(undefined), []);
  assertEquals(readSavedColours(Array.from({ length: 50 }, (_, i) => `#1111${i.toString(16).padStart(2, '0')}`)).length, MAX_SAVED_COLOURS);
});

Deno.test('the saved colours are kept with the workspace: stored, read back after a reload, and sent to the server', () => {
  const doc = { ...indiaWorkspace(), colours: ['#f23645', '#2962ff'] };
  // What localStorage and the server hold is the document as JSON.
  const back = validate(JSON.parse(JSON.stringify(doc)))!;
  assertEquals(back.colours, ['#f23645', '#2962ff']);
  assertEquals(validate(JSON.parse(JSON.stringify({ ...doc, colours: ['#F23645', 'x', '#f23645'] })))!.colours, ['#f23645'], 'cleaned as read');
  assertEquals(validate(JSON.parse(JSON.stringify(indiaWorkspace())))!.colours, [], 'a workspace from before has none');
});

Deno.test('two browsers: the saved colours of the one that changed them survive the merge', () => {
  const base = validate(JSON.parse(JSON.stringify({ ...indiaWorkspace(), savedAt: 1, colours: ['#111111'] })))!;
  const ours = { ...structuredClone(base), savedAt: 5, colours: ['#f23645', '#111111'] };
  // The other changed something else, later.
  const theirs = { ...structuredClone(base), savedAt: 9, name: 'Renamed' };
  const merged = merge3(ours, theirs, base);
  assertEquals(merged.colours, ['#f23645', '#111111']);
  assertEquals(merged.name, 'Renamed');
});
