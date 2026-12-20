import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Player } from "./player";

// WebKit 처럼 재생 중 currentTime 이 읽을 때마다 달라지는 재생기를 흉내 낸다.
class JitterAudio extends EventTarget {
  preload = "";
  src = "";
  playbackRate = 1;
  duration = 100;
  reads = 0;
  base = 12;
  get currentTime(): number {
    this.reads += 1;
    return this.base + this.reads * 0.0001;
  }
  set currentTime(v: number) {
    this.base = v;
    this.reads = 0;
  }
  pause() {}
  load() {}
  removeAttribute() {}
  play() {
    return Promise.resolve();
  }
}

let audio: JitterAudio;

beforeEach(() => {
  vi.stubGlobal("Audio", function () {
    audio = new JitterAudio();
    return audio;
  });
  vi.stubGlobal("requestAnimationFrame", () => 0);
  vi.stubGlobal("cancelAnimationFrame", () => {});
});
afterEach(() => vi.unstubAllGlobals());

describe("Player.time", () => {
  it("returns the same value on every read until it notifies again", () => {
    const player = new Player();
    player.load("blob:x", 100);
    audio.dispatchEvent(new Event("timeupdate"));
    const first = player.time;
    expect(first).toBeCloseTo(12, 1);
    for (let i = 0; i < 20; i++) expect(player.time).toBe(first);
    // getSnapshot 이 읽는 동안 audio.currentTime 을 건드리지 않는다.
    const reads = audio.reads;
    player.time;
    player.time;
    expect(audio.reads).toBe(reads);
  });

  it("updates when it notifies and notifies subscribers", () => {
    const player = new Player();
    player.load("blob:x", 100);
    const cb = vi.fn();
    player.subscribeTime(cb);
    player.seek(30);
    expect(player.time).toBeCloseTo(30, 1);
    expect(cb).toHaveBeenCalled();
    const stable = player.time;
    expect(player.time).toBe(stable);
  });
});
