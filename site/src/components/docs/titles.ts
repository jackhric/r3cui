// What a title wears: "r3cui" is drawn as the wordmark and "Unfolded Circle" gets its mark
// (`.r3cui-word` and `.uc-mark` in styles/docs.css). The words stay in the page for readers and search.
const NAME = 'r3cui';
const MAKER = 'Unfolded Circle';

export const dress = (text: string) =>
  text.replaceAll(NAME, `<span class="r3cui-word">${NAME}</span>`).replaceAll(MAKER, `<span class="uc-mark" aria-hidden="true"></span>${MAKER}`);

export const escape = (text: string) => text.replace(/[&<>]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[c]!);
