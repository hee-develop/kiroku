const TONE_HZ = 220;

export function createToneWav(durationSec: number): Uint8Array<ArrayBuffer> {
  const SAMPLE_RATE = durationSec > 1800 ? 3000 : 8000;
  const samples = Math.max(1, Math.ceil(durationSec * SAMPLE_RATE));
  const bytes = new Uint8Array(new ArrayBuffer(44 + samples));
  const view = new DataView(bytes.buffer);
  const writeStr = (offset: number, s: string) => {
    for (let i = 0; i < s.length; i++) bytes[offset + i] = s.charCodeAt(i);
  };
  writeStr(0, "RIFF");
  view.setUint32(4, 36 + samples, true);
  writeStr(8, "WAVE");
  writeStr(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, SAMPLE_RATE, true);
  view.setUint32(28, SAMPLE_RATE, true);
  view.setUint16(32, 1, true);
  view.setUint16(34, 8, true);
  writeStr(36, "data");
  view.setUint32(40, samples, true);
  const step = (2 * Math.PI * TONE_HZ) / SAMPLE_RATE;
  for (let i = 0; i < samples; i++) bytes[44 + i] = 128 + Math.round(Math.sin(i * step) * 3);
  return bytes;
}
