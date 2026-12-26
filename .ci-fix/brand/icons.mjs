import { Resvg } from '@resvg/resvg-js';
import fs from 'node:fs';
const wt = process.argv[2];
const logo = fs.readFileSync(wt + '/assets/branding/vokaledit-icon.svg', 'utf8');
const banner = fs.readFileSync(wt + '/assets/branding/vokaledit-banner.svg', 'utf8');
function render(svg, width) {
  return new Resvg(svg, { fitTo: { mode: 'width', value: width } }).render().asPng();
}
fs.writeFileSync(wt + '/assets/branding/vokaledit-icon.png', render(logo, 256));
fs.writeFileSync(wt + '/assets/branding/vokaledit-banner.png', render(banner, 513));
const sizes = [16, 24, 32, 48, 64, 128, 256];
const pngs = sizes.map((s) => render(logo, s));
const header = Buffer.alloc(6);
header.writeUInt16LE(0, 0); header.writeUInt16LE(1, 2); header.writeUInt16LE(sizes.length, 4);
const entries = Buffer.alloc(16 * sizes.length);
let offset = 6 + 16 * sizes.length;
pngs.forEach((png, i) => {
  const s = sizes[i];
  const e = i * 16;
  entries.writeUInt8(s >= 256 ? 0 : s, e);
  entries.writeUInt8(s >= 256 ? 0 : s, e + 1);
  entries.writeUInt8(0, e + 2);
  entries.writeUInt8(0, e + 3);
  entries.writeUInt16LE(1, e + 4);
  entries.writeUInt16LE(32, e + 6);
  entries.writeUInt32LE(png.length, e + 8);
  entries.writeUInt32LE(offset, e + 12);
  offset += png.length;
});
fs.writeFileSync(wt + '/assets/branding/vokaledit-icon.ico', Buffer.concat([header, entries, ...pngs]));
console.log('ico bytes', offset);
