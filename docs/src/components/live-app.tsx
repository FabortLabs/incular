import { Maximize2, Minus, Square, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

const base = import.meta.env.BASE_URL;

/** Whether to run the app in the page rather than show its picture. */
function canRun(): boolean {
  const { connection } = navigator as Navigator & {
    connection?: { saveData?: boolean };
  };
  return (
    !connection?.saveData &&
    window.matchMedia("(hover: hover) and (min-width: 900px)").matches
  );
}

/**
 * Leaves scrolling to the page until the app is clicked, so that nobody gets
 * stuck in it on the way down, and Escape hands the keyboard back.
 */
function keepPageUsable(
  frame: HTMLIFrameElement,
  onLeave: () => void,
): () => void {
  const inner = frame.contentWindow;
  if (!inner) return () => {};
  let used = false;
  const enter = () => {
    used = true;
  };
  const leave = () => {
    used = false;
  };
  const wheel = (event: Event) => {
    if (!used) event.stopImmediatePropagation();
  };
  const key = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      leave();
      onLeave();
    }
  };
  inner.addEventListener("pointerdown", enter, true);
  inner.addEventListener("wheel", wheel, true);
  inner.addEventListener("keydown", key, true);
  frame.addEventListener("pointerleave", leave);
  return () => {
    inner.removeEventListener("pointerdown", enter, true);
    inner.removeEventListener("wheel", wheel, true);
    inner.removeEventListener("keydown", key, true);
    frame.removeEventListener("pointerleave", leave);
  };
}

export interface LiveAppProps {
  /** The example's directory in `public/apps`. */
  name: string;
  title: string;
  /** What the picture shows. */
  alt: string;
  /** Called with the running app's window, once it has drawn. */
  onReady?: (app: Window) => (() => void) | undefined;
}

/**
 * An example in a window. It starts as a picture and becomes the app itself
 * where there is a mouse and room for it; elsewhere it opens on its own page.
 */
export function LiveApp({ name, title, alt, onReady }: LiveAppProps) {
  const stage = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  const link = useRef<HTMLAnchorElement>(null);
  const [wanted, setWanted] = useState(false);
  const [ready, setReady] = useState(false);
  const page = `${base}apps/${name}/index.html`;

  useEffect(() => {
    if (!stage.current || !canRun()) return;
    const near = new IntersectionObserver(
      ([entry]) => {
        if (!entry?.isIntersecting) return;
        near.disconnect();
        setWanted(true);
      },
      { rootMargin: "300px" },
    );
    near.observe(stage.current);
    return () => near.disconnect();
  }, []);

  useEffect(() => {
    if (!wanted) return;
    const listen = (event: MessageEvent) => {
      if (
        event.source === frame.current?.contentWindow &&
        event.data === "incular:ready"
      ) {
        setReady(true);
      }
    };
    window.addEventListener("message", listen);
    return () => window.removeEventListener("message", listen);
  }, [wanted]);

  useEffect(() => {
    if (!ready || !frame.current?.contentWindow) return;
    const release = keepPageUsable(frame.current, () => link.current?.focus());
    const stop = onReady?.(frame.current.contentWindow);
    return () => {
      release();
      stop?.();
    };
  }, [ready, onReady]);

  return (
    <div className="window" data-app={name} data-running={ready}>
      <div className="window-bar">
        <span>{title}</span>
        <span className="window-buttons" aria-hidden="true">
          <Minus size={16} />
          <Square size={13} />
          <X size={17} />
        </span>
      </div>
      <div className="window-body" ref={stage}>
        {(["light", "dark"] as const).map((theme) => (
          <picture key={theme} className={`window-picture-${theme}`}>
            <source
              media="(max-width: 700px)"
              srcSet={`${base}apps/${name}/narrow-${theme}.webp`}
            />
            <img
              src={`${base}apps/${name}/wide-${theme}.webp`}
              alt={alt}
              loading={name === "issue_tracker" ? "eager" : "lazy"}
            />
          </picture>
        ))}
        {wanted && (
          <iframe
            ref={frame}
            src={page}
            title={`${title}, running`}
            // Tab would go to the app and not come back.
            tabIndex={-1}
          />
        )}
      </div>
      <a ref={link} className="window-open" href={page}>
        <Maximize2 size={15} aria-hidden="true" /> Open the app
        <span className="sr-only">: {title}</span>
      </a>
    </div>
  );
}
