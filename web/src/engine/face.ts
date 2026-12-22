/** A bundled font brought into a worker, which sees none of the page's: `stack`'s first family from `url`, every weight in it. Failed, the stack's next stands. */
export function loadFace(stack: string, url: string, then: () => void): void {
  const face = new FontFace(stack.split(',')[0]!, `url(${url})`, { weight: '400 700' });
  (self as unknown as { fonts: FontFaceSet }).fonts.add(face);
  face.load().then(then, () => {});
}
