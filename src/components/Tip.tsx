import { useEffect, useRef } from "react";

const SHOW_DELAY_MS = 260;

/** One shared tooltip for every element with data-tip, with hover intent & viewport clamping. */
export function Tip() {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = ref.current!;
    let timer: number | undefined;
    let activeTarget: HTMLElement | null = null;
    let visibleFor: HTMLElement | null = null;
    let lastEvent: MouseEvent | null = null;

    const hide = () => {
      if (timer !== undefined) {
        clearTimeout(timer);
        timer = undefined;
      }
      activeTarget = null;
      visibleFor = null;
      el.hidden = true;
    };

    const renderAt = (target: HTMLElement, event: MouseEvent) => {
      const tipText = target.dataset.tip || "";
      if (!tipText) {
        hide();
        return;
      }
      el.hidden = false;
      el.textContent = "";
      for (const [i, line] of tipText.split("\n").entries()) {
        if (i) el.appendChild(document.createElement("br"));
        el.appendChild(document.createTextNode(line));
      }
      const w = el.offsetWidth;
      const h = el.offsetHeight;
      const rightX = event.clientX + 18;
      const left = rightX + w <= window.innerWidth - 6
        ? rightX
        : Math.max(6, event.clientX - w - 16);
      const top = Math.min(Math.max(8, event.clientY - 10), Math.max(8, window.innerHeight - h - 32));
      el.style.left = `${left}px`;
      el.style.top = `${top}px`;
    };

    const move = (e: MouseEvent) => {
      const t = (e.target as HTMLElement | null)?.closest?.("[data-tip]") as HTMLElement | null;
      if (!t || !t.dataset.tip) {
        hide();
        return;
      }
      lastEvent = e;
      if (visibleFor === t) {
        renderAt(t, e);
        return;
      }
      if (activeTarget === t) return;

      if (timer !== undefined) clearTimeout(timer);
      el.hidden = true;
      visibleFor = null;
      activeTarget = t;
      timer = window.setTimeout(() => {
        timer = undefined;
        if (!activeTarget || !activeTarget.isConnected || !lastEvent) return;
        visibleFor = activeTarget;
        renderAt(activeTarget, lastEvent);
      }, SHOW_DELAY_MS);
    };

    document.addEventListener("mousemove", move);
    document.addEventListener("mouseleave", hide);
    document.addEventListener("mousedown", hide);
    document.addEventListener("keydown", hide);
    document.addEventListener("scroll", hide, true);
    return () => {
      hide();
      document.removeEventListener("mousemove", move);
      document.removeEventListener("mouseleave", hide);
      document.removeEventListener("mousedown", hide);
      document.removeEventListener("keydown", hide);
      document.removeEventListener("scroll", hide, true);
    };
  }, []);

  return <div ref={ref} className="tip" hidden />;
}
