export interface PlayerState {
  src: string | null;
  playing: boolean;
  rate: number;
  duration: number;
  error: boolean;
}

export class Player {
  private audio: HTMLAudioElement;
  private state: PlayerState = { src: null, playing: false, rate: 1, duration: 0, error: false };
  private stateListeners = new Set<() => void>();
  private timeListeners = new Set<() => void>();
  private raf = 0;
  private fallbackDuration = 0;

  constructor() {
    this.audio = new Audio();
    this.audio.preload = "metadata";
    const a = this.audio;
    a.addEventListener("play", () => {
      this.setState({ playing: true });
      this.tick();
    });
    a.addEventListener("pause", () => {
      this.setState({ playing: false });
      this.notifyTime();
    });
    a.addEventListener("ended", () => {
      this.setState({ playing: false });
      this.notifyTime();
    });
    a.addEventListener("seeked", () => this.notifyTime());
    a.addEventListener("timeupdate", () => this.notifyTime());
    a.addEventListener("loadedmetadata", () => this.syncDuration());
    a.addEventListener("durationchange", () => this.syncDuration());
    a.addEventListener("error", () => {
      if (this.state.src) this.setState({ error: true, playing: false });
    });
  }

  getState = (): PlayerState => this.state;

  subscribeState = (cb: () => void) => {
    this.stateListeners.add(cb);
    return () => {
      this.stateListeners.delete(cb);
    };
  };

  subscribeTime = (cb: () => void) => {
    this.timeListeners.add(cb);
    return () => {
      this.timeListeners.delete(cb);
    };
  };

  get time(): number {
    return this.audio.currentTime;
  }

  load(src: string | null, fallbackDuration: number): void {
    if (this.state.src === src) {
      this.fallbackDuration = fallbackDuration;
      this.syncDuration();
      return;
    }
    this.audio.pause();
    this.fallbackDuration = fallbackDuration;
    if (src) {
      this.audio.src = src;
      this.audio.playbackRate = this.state.rate;
    } else {
      this.audio.removeAttribute("src");
      this.audio.load();
    }
    this.state = { ...this.state, src, playing: false, error: false, duration: fallbackDuration };
    this.emitState();
    this.notifyTime();
  }

  play(): void {
    if (!this.state.src) return;
    void this.audio.play().catch(() => this.setState({ error: true, playing: false }));
  }

  pause(): void {
    this.audio.pause();
  }

  toggle(): void {
    if (this.state.playing) this.pause();
    else this.play();
  }

  seek(sec: number, andPlay = false): void {
    if (!this.state.src) return;
    const max = this.state.duration > 0 ? this.state.duration : sec;
    this.audio.currentTime = Math.max(0, Math.min(sec, max));
    this.notifyTime();
    if (andPlay) this.play();
  }

  setRate(rate: number): void {
    this.audio.playbackRate = rate;
    this.setState({ rate });
  }

  private syncDuration(): void {
    const d = this.audio.duration;
    const duration = Number.isFinite(d) && d > 0 ? d : this.fallbackDuration;
    if (duration !== this.state.duration) this.setState({ duration });
  }

  private tick = () => {
    cancelAnimationFrame(this.raf);
    if (!this.state.playing) return;
    this.notifyTime();
    this.raf = requestAnimationFrame(this.tick);
  };

  private setState(patch: Partial<PlayerState>): void {
    this.state = { ...this.state, ...patch };
    this.emitState();
  }

  private emitState(): void {
    this.stateListeners.forEach((cb) => cb());
  }

  private notifyTime(): void {
    this.timeListeners.forEach((cb) => cb());
  }
}
