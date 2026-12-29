import { Link } from "@tanstack/react-router";
import { HomeLayout, useHomeLayout } from "fumadocs-ui/layouts/home";
import { ArrowRight, Check, Copy, Menu, X } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { LiveApp } from "@/components/live-app";
import { Logo } from "@/components/logo";
import { baseOptions } from "@/lib/layout.shared";
import { gitConfig } from "@/lib/shared";

const base = import.meta.env.BASE_URL;
const githubUrl = `https://github.com/${gitConfig.user}/${gitConfig.repo}`;
const componentsUrl = "https://fabortlabs.github.io/incular-registry/";

const commands = [
  `cargo install --git ${githubUrl} incular-cli`,
  "cargo incular new my-app",
  "cd my-app && cargo incular run",
];

/** The counter example without its colors. */
const counter: { text: string; does?: "write" | "read" }[] = [
  { text: "let count = Signal::new(0);" },
  { text: "" },
  { text: "Application::new(move |_| {" },
  { text: "    let clicks = count.clone();" },
  { text: "    let content = Column::new([" },
  {
    text: "        Widget::from(Text::new(count.get().to_string())),",
    does: "read",
  },
  { text: '        FilledButton::new("Increment")' },
  {
    text: "            .on_click(move || clicks.update(|n| *n += 1))",
    does: "write",
  },
  { text: "            .into()," },
  { text: "    ]);" },
  { text: "    Directionality::new(TextDirection::Ltr, content).into()" },
  { text: "})" },
];

const included = [
  {
    title: "Hot reload",
    text: "Save a file and the running window changes. Scroll positions, focus and typed text stay.",
    path: "api/platform/hot-reload",
  },
  {
    title: "Widgets",
    text: "Layout, text editing, forms, long lists, windows, routing and animation.",
    path: "api/overview",
  },
  {
    title: "Your own look",
    text: "Themed controls, Material 3, or a canvas to draw on.",
    path: "api/design/theme",
  },
  {
    title: "Screen readers",
    text: "Every interface is described to the accessibility tools of its system.",
    path: "api/platform/semantics",
  },
  {
    title: "Drawn by the GPU",
    text: "Smooth text, shapes and effects, and the same picture on every system.",
    path: "introduction/what-is-incular",
  },
];

const components = [
  ["command", "A command palette"],
  ["gantt", "A Gantt chart"],
  ["meeting-picker", "A picker of meeting times"],
  ["color-picker", "A color picker"],
  ["check-alert", "An alert about failed checks"],
  ["calendar", "A calendar"],
] as const;

function DocsLink({
  path = "introduction/quick-start",
  className,
  children,
  onClick,
}: {
  path?: string;
  className?: string;
  children: ReactNode;
  onClick?: () => void;
}) {
  return (
    <Link
      to="/docs/$"
      params={{ _splat: path }}
      className={className}
      onClick={onClick}
    >
      {children}
    </Link>
  );
}

function LandingHeader() {
  const { slots } = useHomeLayout();
  const [open, setOpen] = useState(false);

  useEffect(() => {
    if (!open) return;
    const close = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("keydown", close);
    return () => document.removeEventListener("keydown", close);
  }, [open]);

  const links = (
    <>
      <DocsLink path="">Docs</DocsLink>
      <a href={componentsUrl}>Components</a>
      <DocsLink path="api/examples">Examples</DocsLink>
      <a href={githubUrl}>GitHub</a>
    </>
  );

  return (
    <header className="landing-header">
      <a href="#landing-content" className="landing-skip">
        Skip to content
      </a>
      <div className="landing-width landing-header-row">
        <slots.navTitle className="landing-brand" />
        <nav aria-label="Main" className="landing-nav">
          {links}
        </nav>
        <div className="landing-tools">
          {slots.searchTrigger && (
            <slots.searchTrigger.sm className="landing-round" />
          )}
          {slots.themeSwitch && <slots.themeSwitch />}
          <DocsLink className="pill pill-small landing-start">
            Get started
          </DocsLink>
          <button
            type="button"
            className="landing-round landing-menu"
            aria-label={open ? "Close the menu" : "Open the menu"}
            aria-expanded={open}
            aria-controls="landing-small-nav"
            onClick={() => setOpen((value) => !value)}
          >
            {open ? <X size={22} /> : <Menu size={22} />}
          </button>
        </div>
      </div>
      <nav
        id="landing-small-nav"
        aria-label="Main"
        className="landing-width landing-small-nav"
        hidden={!open}
      >
        {links}
        <DocsLink>Get started</DocsLink>
      </nav>
    </header>
  );
}

function CopyButton({ text }: { text: string }) {
  const [status, setStatus] = useState<"idle" | "copied" | "failed">("idle");

  useEffect(() => {
    if (status === "idle") return;
    const timeout = window.setTimeout(() => setStatus("idle"), 2500);
    return () => window.clearTimeout(timeout);
  }, [status]);

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setStatus("copied");
    } catch {
      setStatus("failed");
    }
  }

  return (
    <button type="button" className="pill pill-small pill-paper" onClick={copy}>
      {status === "copied" ? <Check size={16} /> : <Copy size={16} />}
      <span role="status">
        {status === "copied" && "Copied"}
        {status === "failed" && "Select it to copy"}
        {status === "idle" && "Copy"}
      </span>
    </button>
  );
}

/** One line of Rust, with its strings and method names picked out. */
function RustLine({ text }: { text: string }) {
  const parts = text.split(/("[^"]*"|\b(?:let|move)\b|\b[A-Z]\w*)/);
  return parts.map((part, index) => {
    const kind = part.startsWith('"')
      ? "string"
      : /^(let|move)$/.test(part)
        ? "keyword"
        : /^[A-Z]/.test(part)
          ? "type"
          : undefined;
    return kind ? (
      // biome-ignore lint/suspicious/noArrayIndexKey: The parts of a line never move.
      <b key={index} className={`rust-${kind}`}>
        {part}
      </b>
    ) : (
      part
    );
  });
}

/**
 * The counter's code beside the counter itself. A click lights the line that
 * changes the value, and then the one that reads it.
 */
function CounterDemo() {
  const [clicks, setClicks] = useState(0);
  const watch = useCallback((app: Window) => {
    // What the app shows is mirrored in its page for screen readers, once
    // they ask for it: the number there is the one that was drawn.
    app.document
      .querySelector<HTMLElement>('[data-incular-semantics="placeholder"]')
      ?.click();
    let shown = 0;
    const observer = new MutationObserver(() => {
      const number = Number(app.document.body.innerText.match(/\d+/)?.[0] ?? 0);
      if (number !== shown) setClicks(number);
      shown = number;
    });
    observer.observe(app.document.body, {
      characterData: true,
      childList: true,
      subtree: true,
    });
    return () => observer.disconnect();
  }, []);

  return (
    <section className="landing-width change" aria-labelledby="change-title">
      <div className="change-code">
        <h2 id="change-title">
          Change a value.
          <br />
          The screen follows.
        </h2>
        <pre>
          <code>
            {counter.map(({ text, does }, index) => (
              <span
                // A new key starts the light again.
                key={does ? `${index}-${clicks}` : index}
                className="change-line"
                data-lit={clicks > 0 ? does : undefined}
              >
                <RustLine text={text} />
                {"\n"}
              </span>
            ))}
          </code>
        </pre>
        <DocsLink path="api/state/signal" className="landing-more">
          How signals work <ArrowRight size={18} aria-hidden="true" />
        </DocsLink>
      </div>
      <div className="change-app">
        <LiveApp
          name="counter"
          title="Counter"
          alt="The counter example: a number over a button that says Increment"
          onReady={watch}
        />
      </div>
    </section>
  );
}

export function LandingPage() {
  return (
    <HomeLayout
      {...baseOptions()}
      slots={{ header: LandingHeader }}
      className="incular-home"
    >
      <div id="landing-content">
        <section className="landing-width hero">
          <h1>
            Native apps,
            <br />
            written in Rust.
          </h1>
          <div className="hero-side">
            <p>
              One codebase for Windows, macOS and Linux. Describe the interface
              once, and Incular redraws only what changes.
            </p>
            <div className="hero-buttons">
              <DocsLink className="pill">Get started</DocsLink>
              <a href={githubUrl} className="pill pill-outline">
                GitHub
              </a>
            </div>
          </div>
        </section>

        <section className="landing-width stage" aria-label="A running app">
          <Logo className="stage-mark" />
          <LiveApp
            name="issue_tracker"
            title="Issue tracker"
            alt="The issue tracker example: a sidebar with projects, a list of issues and the details of the selected one"
          />
          <p className="stage-note">
            <strong>This is an Incular app.</strong> The same Rust code opens in
            a native window.{" "}
            <a
              href={`${githubUrl}/tree/${gitConfig.branch}/examples/issue_tracker`}
            >
              Read its source
            </a>
          </p>
        </section>

        <CounterDemo />

        <section className="landing-width" aria-labelledby="included-title">
          <h2 id="included-title">What’s included</h2>
          <ul className="included">
            {included.map((item) => (
              <li key={item.path}>
                <DocsLink path={item.path}>
                  <h3>{item.title}</h3>
                  <p>{item.text}</p>
                  <ArrowRight size={24} aria-hidden="true" />
                </DocsLink>
              </li>
            ))}
          </ul>
        </section>

        <section
          className="landing-width library"
          aria-labelledby="library-title"
        >
          <div className="library-text">
            <h2 id="library-title">Don’t start from an empty window</h2>
            <p>
              Incular UI has hundreds of components. Add one and its source is
              copied into your app, to change as you like.
            </p>
            <a href={componentsUrl} className="pill">
              Browse the components
            </a>
          </div>
          <ul className="library-pictures">
            {components.map(([name, alt]) => (
              <li key={name}>
                {(["light", "dark"] as const).map((theme) => (
                  <img
                    key={theme}
                    className={`window-picture-${theme}`}
                    src={`${base}components/${name}-${theme}.webp`}
                    alt={alt}
                    loading="lazy"
                  />
                ))}
              </li>
            ))}
          </ul>
        </section>

        <footer className="closing">
          <div className="landing-width">
            <section className="closing-start" aria-labelledby="start-title">
              <h2 id="start-title">Start with three lines</h2>
              <div>
                <pre>
                  <code>{commands.join("\n")}</code>
                </pre>
                <div className="closing-actions">
                  <CopyButton text={commands.join("\n")} />
                  <DocsLink path="introduction/installation">
                    What you need first
                  </DocsLink>
                </div>
                <p>
                  Incular is before version 1.0, so parts of it may change. The
                  web, Android and iOS are experimental.
                </p>
              </div>
            </section>
            <div className="closing-links">
              <span className="landing-brand">
                <Logo className="size-6" /> Incular
              </span>
              <nav aria-label="Footer">
                <DocsLink path="">Docs</DocsLink>
                <a href={componentsUrl}>Components</a>
                <a href={githubUrl}>GitHub</a>
                <a href="https://crates.io/crates/incular">crates.io</a>
                <a href={`${githubUrl}/blob/${gitConfig.branch}/LICENSE`}>
                  Apache 2.0
                </a>
                <a href="https://fabort.com/">Made by Fabort</a>
              </nav>
            </div>
          </div>
        </footer>
      </div>
    </HomeLayout>
  );
}
