import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount, type Component } from 'solid-js';
import Icon from '../../components/Icon';
import { useApp } from '../../lib/app';
import { useWorkspace } from '../../lib/workspace';
import fireworksSoundUrl from '../../assets/newyear-fireworks.mp3';

const SNOWFLAKES = Array.from({ length: 14 }, (_, index) => ({
  left: (index * 67 + 13) % 100,
  delay: -((index * 17) % 16),
  duration: 11 + (index % 7),
  size: 5 + (index % 4) * 2,
  drift: (index % 2 === 0 ? 1 : -1) * (10 + (index % 4) * 8),
}));

const FIREWORK_EVENTS = [
  { id: 'b01', t: 2.74, left: '18%', top: '30%', color: '#7dd3fc' },
  { id: 'b02', t: 3.14, left: '74%', top: '20%', color: '#fbbf24' },
  { id: 'b03', t: 3.48, left: '50%', top: '42%', color: '#f472b6' },
  { id: 'b04', t: 4.14, left: '86%', top: '54%', color: '#86efac' },
  { id: 'b05', t: 4.96, left: '34%', top: '60%', color: '#c4b5fd' },
  { id: 'b06', t: 8.46, left: '22%', top: '24%', color: '#fbbf24' },
  { id: 'b07', t: 8.98, left: '68%', top: '30%', color: '#7dd3fc' },
  { id: 'b08', t: 9.8, left: '44%', top: '24%', color: '#f472b6' },
  { id: 'b09', t: 10.74, left: '80%', top: '38%', color: '#86efac' },
  { id: 'b10', t: 12.18, left: '30%', top: '40%', color: '#c4b5fd' },
  { id: 'b11', t: 24.56, left: '24%', top: '30%', color: '#fbbf24' },
  { id: 'b12', t: 26.36, left: '70%', top: '24%', color: '#7dd3fc' },
  { id: 'b13', t: 27.34, left: '48%', top: '38%', color: '#f472b6' },
  { id: 'b14', t: 27.78, left: '82%', top: '50%', color: '#86efac' },
  { id: 'b15', t: 28.06, left: '36%', top: '56%', color: '#c4b5fd' },
  { id: 'b16', t: 28.36, left: '64%', top: '44%', color: '#fbbf24' },
  { id: 'b17', t: 29.04, left: '22%', top: '46%', color: '#7dd3fc' },
  { id: 'b18', t: 29.4, left: '78%', top: '30%', color: '#f472b6' },
];

const FIREWORK_COLORS = ['#7dd3fc', '#fbbf24', '#f472b6', '#86efac', '#c4b5fd'];

export function newYearPhase(now: Date, enabled: boolean, seenYear: number | null | undefined) {
  if (!enabled) return { ambient: false, celebrate: false, year: now.getFullYear() };
  const month = now.getMonth();
  const day = now.getDate();
  const year = now.getFullYear();
  const ambient = (month === 11 && day === 31) || (month === 0 && day >= 1 && day <= 3);
  const celebrate = month === 0 && day === 1 && seenYear !== year;
  return { ambient, celebrate, year };
}

type FireworkEvent = (typeof FIREWORK_EVENTS)[number];

const NewYearEffects: Component = () => {
  const app = useApp();
  const ws = useWorkspace();
  const [now, setNow] = createSignal(new Date());
  const [celebrating, setCelebrating] = createSignal(false);
  const [celebrationYear, setCelebrationYear] = createSignal(new Date().getFullYear());
  const [activeBursts, setActiveBursts] = createSignal<FireworkEvent[]>([]);
  const triggeredYears = new Set<number>();
  let hideTimer: number | undefined;
  let audioPoll: number | undefined;
  let fireworksAudio: HTMLAudioElement | null = null;

  const enabled = createMemo(() => ws.settings().new_year_effects_enabled !== false);
  const reducedMotion = createMemo(() => !!ws.settings().reduced_motion);
  const phase = createMemo(() => newYearPhase(now(), enabled(), ws.settings().new_year_seen_year));

  function stopCelebration() {
    if (hideTimer) {
      window.clearTimeout(hideTimer);
      hideTimer = undefined;
    }
    if (audioPoll) {
      window.clearInterval(audioPoll);
      audioPoll = undefined;
    }
    if (fireworksAudio) {
      fireworksAudio.pause();
      fireworksAudio.currentTime = 0;
      fireworksAudio = null;
    }
    setActiveBursts([]);
    setCelebrating(false);
  }

  function startCelebration() {
    stopCelebrationAudio();
    setActiveBursts([]);
    setCelebrating(true);
    const audio = new Audio(fireworksSoundUrl);
    audio.preload = 'auto';
    audio.volume = 0.9;
    fireworksAudio = audio;
    const fired = new Set<string>();
    const fallbackStart = performance.now();
    const poll = window.setInterval(() => {
      if (fireworksAudio !== audio) {
        window.clearInterval(poll);
        return;
      }
      const elapsed = audio.paused ? (performance.now() - fallbackStart) / 1000 : audio.currentTime;
      for (const event of FIREWORK_EVENTS) {
        if (!fired.has(event.id) && elapsed >= event.t) {
          fired.add(event.id);
          setActiveBursts((list) => [...list, event]);
        }
      }
      if (elapsed >= 32 && (audio.ended || audio.paused)) {
        window.clearInterval(poll);
        audioPoll = undefined;
        hideTimer = window.setTimeout(() => stopCelebration(), 1200);
      }
    }, 25);
    audioPoll = poll;
    audio.addEventListener('ended', () => {
      if (fireworksAudio !== audio) return;
      if (audioPoll) {
        window.clearInterval(audioPoll);
        audioPoll = undefined;
      }
      hideTimer = window.setTimeout(() => stopCelebration(), 1200);
    });
    void audio.play().catch(() => {
      /* if autoplay is blocked, visuals still follow the timeline */
    });
  }

  function stopCelebrationAudio() {
    if (audioPoll) {
      window.clearInterval(audioPoll);
      audioPoll = undefined;
    }
    if (fireworksAudio) {
      fireworksAudio.pause();
      fireworksAudio.currentTime = 0;
      fireworksAudio = null;
    }
  }

  onMount(() => {
    const timer = window.setInterval(() => setNow(new Date()), 1000);
    onCleanup(() => {
      window.clearInterval(timer);
      stopCelebration();
    });
  });

  createEffect(() => {
    if (!ws.booted()) return;
    const current = phase();
    if (!current.celebrate || triggeredYears.has(current.year)) return;
    triggeredYears.add(current.year);
    setCelebrationYear(current.year);
    startCelebration();
    void app.bridge.set_setting('new_year_seen_year', String(current.year)).catch(() => {});
  });

  createEffect(() => {
    if (!enabled() && celebrating()) stopCelebration();
  });

  return (
    <Show when={enabled() && (phase().ambient || celebrating())}>
      <div class={`newyear-layer ${reducedMotion() ? 'is-reduced' : ''}`} aria-hidden={!celebrating()}>
        <Show when={phase().ambient}>
          <div class="newyear-ambient" aria-hidden="true">
            <div class="newyear-garland">
              <svg viewBox="0 0 900 70" preserveAspectRatio="none">
                <path d="M0 8 Q 150 52 300 12 T 600 12 T 900 8" fill="none" stroke="rgba(134, 239, 172, 0.55)" stroke-width="3" />
                <For each={Array.from({ length: 15 }, (_, i) => i)}>
                  {(i) => {
                    const x = 28 + i * 60;
                    const y = 20 + Math.abs(Math.sin((i + 1) * 0.9)) * 28;
                    return <circle cx={x} cy={y} r={i % 3 === 0 ? 6 : 4.5} fill={FIREWORK_COLORS[i % FIREWORK_COLORS.length]} class="newyear-bulb" style={`animation-delay:-${(i * 0.22) % 2.2}s`} />;
                  }}
                </For>
              </svg>
            </div>
            <div class="newyear-tree newyear-tree-left">
              <svg viewBox="0 0 120 160">
                <rect x="52" y="112" width="16" height="42" rx="5" fill="#6b4423" />
                <path d="M60 8 94 66H26L60 8Z" fill="#1f7a4d" />
                <path d="M60 44 102 108H18L60 44Z" fill="#248257" />
                <path d="M60 78 108 132H12L60 78Z" fill="#2b8f60" />
                <path d="M37 55 60 8l8 17-11 2-9 18-11 10Z" fill="rgba(255,255,255,0.75)" />
                <circle cx="47" cy="90" r="4" fill="#fbbf24" />
                <circle cx="74" cy="112" r="4" fill="#f472b6" />
                <circle cx="58" cy="120" r="4" fill="#7dd3fc" />
              </svg>
            </div>
            <div class="newyear-tree newyear-tree-right">
              <svg viewBox="0 0 120 160">
                <rect x="52" y="112" width="16" height="42" rx="5" fill="#6b4423" />
                <path d="M60 8 94 66H26L60 8Z" fill="#1f7a4d" />
                <path d="M60 44 102 108H18L60 44Z" fill="#248257" />
                <path d="M60 78 108 132H12L60 78Z" fill="#2b8f60" />
                <path d="M37 55 60 8l8 17-11 2-9 18-11 10Z" fill="rgba(255,255,255,0.75)" />
                <circle cx="66" cy="86" r="4" fill="#fbbf24" />
                <circle cx="40" cy="110" r="4" fill="#f472b6" />
                <circle cx="66" cy="118" r="4" fill="#7dd3fc" />
              </svg>
            </div>
            <Show when={!reducedMotion()}>
              <For each={SNOWFLAKES}>
                {(flake) => (
                  <span
                    class="newyear-snowflake"
                    style={`left:${flake.left}%;width:${flake.size}px;height:${flake.size}px;animation-delay:${flake.delay}s;animation-duration:${flake.duration}s;--drift:${flake.drift}px`}
                  />
                )}
              </For>
            </Show>
          </div>
        </Show>

        <Show when={celebrating()}>
          <div class="newyear-celebration" role="status" aria-live="polite">
            <Show when={!reducedMotion()}>
              <div class="newyear-fireworks" aria-hidden="true">
                <For each={activeBursts()}>
                  {(burst) => (
                    <div class="newyear-firework" style={`left:${burst.left};top:${burst.top};color:${burst.color}`}>
                      <For each={Array.from({ length: 28 }, (_, i) => i)}>
                        {(i) => {
                          const color = FIREWORK_COLORS[(i + Math.round(burst.t * 10)) % FIREWORK_COLORS.length];
                          return (
                            <span
                              style={`--angle:${(i * 360) / 28}deg;--distance:${86 + (i % 4) * 24}px;--delay:${(i % 3) * 0.04}s;color:${color};background:${color}`}
                            />
                          );
                        }}
                      </For>
                    </div>
                  )}
                </For>
              </div>
            </Show>
            <div class="newyear-greeting">
              <button type="button" class="newyear-close" aria-label="Dismiss New Year greeting" onClick={stopCelebration}>
                <Icon name="x" size={15} />
              </button>
              <div class="newyear-greeting-kicker">
                <span class="newyear-flourish" aria-hidden="true" />
                <span>✦ {celebrationYear()} ✦</span>
                <span class="newyear-flourish" aria-hidden="true" />
              </div>
              <h2 class="newyear-greeting-title">Happy New Year!</h2>
              <p class="newyear-greeting-sub">Wishing you a bright and cozy year ahead</p>
            </div>
          </div>
        </Show>
      </div>
    </Show>
  );
};

export default NewYearEffects;
