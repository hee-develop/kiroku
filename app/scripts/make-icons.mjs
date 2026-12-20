// 앱 아이콘 원본과 메뉴바 아이콘을 코드로 그린다. 사용: node scripts/make-icons.mjs
// 그린 뒤 `pnpm tauri icon src-tauri/icons/source.png`로 플랫폼별 아이콘을 만든다.
import { deflateSync } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const out = join(dirname(fileURLToPath(import.meta.url)), "..", "src-tauri", "icons");
mkdirSync(out, { recursive: true });

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = (buf) => {
  let c = 0xffffffff;
  for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
const chunk = (type, data) => {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
};
const png = (size, rgba) => {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size, 0);
  header.writeUInt32BE(size, 4);
  header[8] = 8;
  header[9] = 6;
  const rows = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++) {
    rows[y * (size * 4 + 1)] = 0;
    rgba.copy(rows, y * (size * 4 + 1) + 1, y * size * 4, (y + 1) * size * 4);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(rows)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
};

// 도형의 포함 여부를 부분 표본으로 재서 가장자리를 부드럽게 한다.
const SS = 4;
const render = (size, shade) => {
  const buf = Buffer.alloc(size * size * 4);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let r = 0, g = 0, b = 0, a = 0;
      for (let sy = 0; sy < SS; sy++) {
        for (let sx = 0; sx < SS; sx++) {
          const px = shade((x + (sx + 0.5) / SS) / size, (y + (sy + 0.5) / SS) / size);
          if (px) {
            r += px[0] * px[3];
            g += px[1] * px[3];
            b += px[2] * px[3];
            a += px[3];
          }
        }
      }
      const n = SS * SS;
      const o = (y * size + x) * 4;
      if (a > 0) {
        buf[o] = Math.round(r / a);
        buf[o + 1] = Math.round(g / a);
        buf[o + 2] = Math.round(b / a);
      }
      buf[o + 3] = Math.round((a / n) * 255);
    }
  }
  return buf;
};

const inRoundRect = (u, v, inset, radius) => {
  const x = Math.min(u - inset, 1 - inset - u);
  const y = Math.min(v - inset, 1 - inset - v);
  if (x < 0 || y < 0) return false;
  if (x >= radius || y >= radius) return true;
  return (radius - x) ** 2 + (radius - y) ** 2 <= radius ** 2;
};
const dist = (u, v) => Math.hypot(u - 0.5, v - 0.5);

// 앱 아이콘: 진한 남색 바탕에 흰 고리와 붉은 점(녹음 표시).
const app = (u, v) => {
  if (!inRoundRect(u, v, 0.06, 0.2)) return null;
  const t = v;
  const base = [28 + 30 * t, 36 + 30 * t, 88 + 50 * t, 1];
  const d = dist(u, v);
  if (d <= 0.14) return [255, 82, 82, 1];
  if (d >= 0.26 && d <= 0.34) return [255, 255, 255, 1];
  return base;
};

// 메뉴바 아이콘: 템플릿 이미지이므로 검정과 투명만 쓴다.
const tray = (u, v) => {
  const d = dist(u, v);
  if (d <= 0.15 || (d >= 0.27 && d <= 0.38)) return [0, 0, 0, 1];
  return null;
};
const trayRecording = (u, v) => (dist(u, v) <= 0.36 ? [235, 64, 52, 1] : null);

writeFileSync(join(out, "source.png"), png(1024, render(1024, app)));
writeFileSync(join(out, "tray.png"), png(44, render(44, tray)));
writeFileSync(join(out, "tray-recording.png"), png(44, render(44, trayRecording)));
console.log("아이콘 원본을 그렸습니다:", out);
