import { useEffect, useRef } from "react";

interface Star {
  x: number;
  y: number;
  baseX: number;
  baseY: number;
  vx: number;
  vy: number;
  radius: number;
  alpha: number;
  accent: boolean;
}

/**
 * Lightweight HTML5 Canvas Starfield with subtle Gravity Mouse Cursor bending.
 * Strictly respects `prefers-reduced-motion: reduce` and keeps GPU/CPU overhead negligible.
 */
export function GravityStarfield() {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    let width = (canvas.width = window.innerWidth);
    let height = (canvas.height = window.innerHeight);

    const starCount = Math.min(115, Math.max(55, Math.floor((width * height) / 18_000)));
    const stars: Star[] = Array.from({ length: starCount }, (_, i) => {
      const x = Math.random() * width;
      const y = Math.random() * height;
      return {
        x,
        y,
        baseX: x,
        baseY: y,
        vx: (Math.random() - 0.5) * 0.08,
        vy: (Math.random() - 0.5) * 0.08,
        radius: Math.random() * 1.35 + 0.45,
        alpha: Math.random() * 0.5 + 0.18,
        accent: i % 11 === 0,
      };
    });

    const pointer = { x: -9999, y: -9999, active: false };
    const onMove = (e: MouseEvent) => {
      pointer.x = e.clientX;
      pointer.y = e.clientY;
      pointer.active = true;
    };
    const onLeave = () => {
      pointer.active = false;
    };
    const onResize = () => {
      width = canvas.width = window.innerWidth;
      height = canvas.height = window.innerHeight;
    };

    window.addEventListener("mousemove", onMove, { passive: true });
    window.addEventListener("mouseleave", onLeave);
    window.addEventListener("resize", onResize);

    let rafId = 0;
    const render = () => {
      ctx.clearRect(0, 0, width, height);

      for (const s of stars) {
        if (!reducedMotion) {
          s.baseX += s.vx;
          s.baseY += s.vy;
          if (s.baseX < 0) s.baseX = width;
          if (s.baseX > width) s.baseX = 0;
          if (s.baseY < 0) s.baseY = height;
          if (s.baseY > height) s.baseY = 0;

          let targetX = s.baseX;
          let targetY = s.baseY;

          // Subtle gravitational lens pull toward cursor within 190px radius
          if (pointer.active) {
            const dx = pointer.x - s.baseX;
            const dy = pointer.y - s.baseY;
            const distSq = dx * dx + dy * dy;
            const maxR = 190;
            if (distSq > 9 && distSq < maxR * maxR) {
              const dist = Math.sqrt(distSq);
              const pull = (1 - dist / maxR) * 18;
              targetX += (dx / dist) * pull;
              targetY += (dy / dist) * pull;
            }
          }

          s.x += (targetX - s.x) * 0.08;
          s.y += (targetY - s.y) * 0.08;
        }

        ctx.beginPath();
        ctx.arc(s.x, s.y, s.radius, 0, Math.PI * 2);
        ctx.fillStyle = s.accent
          ? `rgba(0, 212, 168, ${s.alpha * 0.85})`
          : `rgba(226, 232, 240, ${s.alpha})`;
        ctx.fill();
      }

      if (!reducedMotion) {
        rafId = requestAnimationFrame(render);
      }
    };

    render();

    return () => {
      cancelAnimationFrame(rafId);
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseleave", onLeave);
      window.removeEventListener("resize", onResize);
    };
  }, []);

  return (
    <canvas
      ref={canvasRef}
      aria-hidden="true"
      className="pointer-events-none fixed inset-0 z-0 opacity-80"
    />
  );
}
