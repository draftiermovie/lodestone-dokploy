"use client";

// Do not import this module statically from other components: Monaco needs
// `window` at module evaluation. Use `@/components/lazy-code-editor` instead.

import {
  diagnosticsFor,
  languageForPath as validationLanguage,
} from "@lodestone/editor";
import Editor, { DiffEditor } from "@monaco-editor/react";
import type * as MonacoNS from "monaco-editor";
import {
  type KeyboardEvent as ReactKeyboardEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { monaco } from "@/lib/monaco";
import {
  defineEditorThemes,
  EDITOR_THEMES,
  SKRIPT_LANGUAGE,
} from "@/lib/skript-language";
import { cn } from "@/lib/utils";

/** A problem shown as a squiggle on a line (1-based). */
export type EditorMarker = {
  line: number;
  message: string;
  severity: "error" | "warning";
};

export type CodeEditorProps = {
  path: string;
  value: string;
  onChange: (value: string) => void;
  onSave: () => void;
  readOnly?: boolean;
  hidden?: boolean;
  /** Problems to underline, e.g. from a Skript reload. */
  markers?: EditorMarker[];
  /** Scroll to and select this line; change `nonce` to repeat it. */
  reveal?: { line: number; nonce: number } | null;
};

const MARKER_OWNER = "lodestone";
/** Separate owner so syntax checks never replace Skript reload markers. */
const VALIDATION_OWNER = "lodestone-validation";
/** Wait for a pause in typing before re-validating. */
const VALIDATION_DELAY_MS = 300;

type EditorInstance = MonacoNS.editor.IStandaloneCodeEditor;

const LANGUAGE_BY_EXTENSION: Record<string, string> = {
  yml: "yaml",
  yaml: "yaml",
  json: "json",
  mcmeta: "json",
  properties: "properties",
  conf: "properties",
  cfg: "properties",
  env: "properties",
  ini: "ini",
  toml: "toml",
  sk: "skript",
  java: "java",
  kt: "kotlin",
  sh: "shell",
  bash: "shell",
  md: "markdown",
};

function languageForPath(path: string): string {
  const name = path.split("/").pop() ?? path;
  // `.env`, `.env.local`, `.env.production`, …
  if (/^\.env(?:\.|$)/.test(name)) return "properties";
  const dot = name.lastIndexOf(".");
  const extension = dot >= 0 ? name.slice(dot + 1).toLowerCase() : "";
  return LANGUAGE_BY_EXTENSION[extension] ?? "plaintext";
}

const PROPERTIES_LANGUAGE: MonacoNS.languages.IMonarchLanguage = {
  tokenizer: {
    root: [
      [/^\s*[#!].*$/, "comment"],
      [/^\s*\[[^\]]*\]/, "type"],
      [/[\w.-]+(?=\s*[=:])/, "variable"],
      [/"/, "string", "@stringDouble"],
      [/'/, "string", "@stringSingle"],
      [/[=:]/, "operator"],
      [/\d+/, "number"],
    ],
    stringDouble: [
      [/[^\\"]+/, "string"],
      [/\\./, "string.escape"],
      [/"/, "string", "@pop"],
    ],
    stringSingle: [
      [/[^\\']+/, "string"],
      [/\\./, "string.escape"],
      [/'/, "string", "@pop"],
    ],
  },
};

const TOML_LANGUAGE: MonacoNS.languages.IMonarchLanguage = {
  tokenizer: {
    root: [
      [/#.*$/, "comment"],
      [/^\s*\[\[?[\w.-]+\]\]?/, "type"],
      [/[\w.-]+(?=\s*=)/, "variable"],
      [/=/, "operator"],
      [/"/, "string", "@stringDouble"],
      [/'/, "string", "@stringSingle"],
      [/\b\d[\d_]*(?:\.\d+)?\b/, "number"],
      [/\b(?:true|false)\b/, "keyword"],
    ],
    stringDouble: [
      [/[^\\"]+/, "string"],
      [/\\./, "string.escape"],
      [/"/, "string", "@pop"],
    ],
    stringSingle: [
      [/[^\\']+/, "string"],
      [/\\./, "string.escape"],
      [/'/, "string", "@pop"],
    ],
  },
};

let languagesRegistered = false;
function registerCustomLanguages() {
  if (languagesRegistered || typeof window === "undefined") return;
  languagesRegistered = true;

  monaco.languages.register({
    id: "properties",
    aliases: ["properties", "conf", "cfg"],
  });
  monaco.languages.setMonarchTokensProvider("properties", PROPERTIES_LANGUAGE);

  monaco.languages.register({ id: "toml", aliases: ["toml"] });
  monaco.languages.setMonarchTokensProvider("toml", TOML_LANGUAGE);

  monaco.languages.register({ id: "skript", aliases: ["skript", "sk"] });
  monaco.languages.setMonarchTokensProvider("skript", SKRIPT_LANGUAGE);
  monaco.languages.setLanguageConfiguration("skript", {
    comments: { lineComment: "#" },
    // Skript colours its own braces and brackets (variables, borders), so
    // Monaco's rainbow bracket colours are turned off for it.
    colorizedBracketPairs: [],
    brackets: [
      ["{", "}"],
      ["(", ")"],
      ["[", "]"],
    ],
    autoClosingPairs: [
      { open: "{", close: "}" },
      { open: "(", close: ")" },
      { open: "[", close: "]" },
      { open: '"', close: '"', notIn: ["string"] },
    ],
    // A line ending in ":" opens a block; indent the next line.
    onEnterRules: [
      {
        beforeText: /:\s*(?:#.*)?$/,
        action: { indentAction: monaco.languages.IndentAction.Indent },
      },
    ],
  });

  defineEditorThemes(monaco);
}

registerCustomLanguages();

export function CodeEditor(props: CodeEditorProps) {
  const {
    path,
    value,
    onChange,
    onSave,
    readOnly = false,
    hidden = false,
    markers,
    reveal,
  } = props;

  const editorRef = useRef<EditorInstance | null>(null);
  const hiddenRef = useRef(hidden);
  const onChangeRef = useRef(onChange);
  const onSaveRef = useRef(onSave);
  const lastSaveRef = useRef(0);

  useEffect(() => {
    hiddenRef.current = hidden;
  }, [hidden]);
  useEffect(() => {
    onChangeRef.current = onChange;
  }, [onChange]);
  useEffect(() => {
    onSaveRef.current = onSave;
  }, [onSave]);

  const [theme, setTheme] = useState<string>(EDITOR_THEMES.light);

  useEffect(() => {
    const root = document.documentElement;
    const sync = () =>
      setTheme(
        root.classList.contains("dark")
          ? EDITOR_THEMES.dark
          : EDITOR_THEMES.light,
      );
    sync();
    const observer = new MutationObserver(sync);
    observer.observe(root, { attributes: true, attributeFilter: ["class"] });
    return () => observer.disconnect();
  }, []);

  const language = useMemo(() => languageForPath(path), [path]);

  // Monaco's addCommand and the wrapper's keydown handler can both see the
  // same Ctrl/Cmd+S. Collapse them into a single save.
  const save = useCallback(() => {
    const now = Date.now();
    if (now - lastSaveRef.current < 50) return;
    lastSaveRef.current = now;
    onSaveRef.current();
  }, []);

  const handleChange = useCallback((next: string | undefined) => {
    onChangeRef.current(next ?? "");
  }, []);

  const handleMount = useCallback(
    (editor: EditorInstance) => {
      editorRef.current = editor;
      setMounted(true);
      editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () =>
        save(),
      );
      if (!hiddenRef.current) {
        requestAnimationFrame(() => {
          editor.layout();
          editor.focus();
        });
      }
    },
    [save],
  );

  // Hidden editors are kept mounted (`display: none`) so caret and undo state
  // survive tab switches. Lay them out and focus them when they become visible.
  useEffect(() => {
    if (hidden || !editorRef.current) return;
    const editor = editorRef.current;
    const frame = requestAnimationFrame(() => {
      editor.layout();
      editor.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [hidden]);

  // Underline the given problems; an empty list clears them.
  const [mounted, setMounted] = useState(false);
  useEffect(() => {
    const model = mounted ? editorRef.current?.getModel() : null;
    if (!model) return;
    monaco.editor.setModelMarkers(
      model,
      MARKER_OWNER,
      (markers ?? []).map((marker) => {
        const line = Math.min(Math.max(marker.line, 1), model.getLineCount());
        return {
          startLineNumber: line,
          endLineNumber: line,
          startColumn: model.getLineFirstNonWhitespaceColumn(line) || 1,
          endColumn: model.getLineMaxColumn(line),
          message: marker.message,
          severity:
            marker.severity === "error"
              ? monaco.MarkerSeverity.Error
              : monaco.MarkerSeverity.Warning,
        };
      }),
    );
  }, [markers, mounted]);

  // Jump once per request (`nonce`), not again when the prop reappears.
  const revealedRef = useRef<number | null>(null);
  useEffect(() => {
    const editor = mounted ? editorRef.current : null;
    const model = editor?.getModel();
    if (!editor || !model || !reveal) return;
    if (revealedRef.current === reveal.nonce) return;
    revealedRef.current = reveal.nonce;
    const line = Math.min(Math.max(reveal.line, 1), model.getLineCount());
    editor.revealLineInCenter(line);
    editor.setSelection({
      startLineNumber: line,
      startColumn: model.getLineFirstNonWhitespaceColumn(line) || 1,
      endLineNumber: line,
      endColumn: model.getLineMaxColumn(line),
    });
    editor.focus();
  }, [reveal, mounted]);

  // YAML, JSON and .properties files are checked as you type; problems show
  // as squiggles (with the parser's message on hover).
  useEffect(() => {
    const editor = mounted ? editorRef.current : null;
    const model = editor?.getModel();
    if (!editor || !model) return;
    const kind = validationLanguage(path, model.getValue());
    if (!["yaml", "json", "properties", "toml"].includes(kind)) return;

    let timer: number | undefined;
    const validate = () => {
      const content = model.getValue();
      monaco.editor.setModelMarkers(
        model,
        VALIDATION_OWNER,
        diagnosticsFor(content, kind).map((problem) => {
          const start = model.getPositionAt(problem.from);
          const end = model.getPositionAt(Math.max(problem.to, problem.from));
          const sameSpot =
            start.lineNumber === end.lineNumber && start.column === end.column;
          return {
            startLineNumber: start.lineNumber,
            startColumn: start.column,
            endLineNumber: end.lineNumber,
            // Underline at least to the end of the word or line.
            endColumn: sameSpot
              ? model.getLineMaxColumn(end.lineNumber)
              : end.column,
            message: problem.message,
            severity:
              problem.severity === "error"
                ? monaco.MarkerSeverity.Error
                : monaco.MarkerSeverity.Warning,
          };
        }),
      );
    };
    validate();
    const subscription = model.onDidChangeContent(() => {
      window.clearTimeout(timer);
      timer = window.setTimeout(validate, VALIDATION_DELAY_MS);
    });
    return () => {
      window.clearTimeout(timer);
      subscription.dispose();
      monaco.editor.setModelMarkers(model, VALIDATION_OWNER, []);
    };
  }, [mounted, path]);

  // Sync external value changes without resetting the model wholesale, which
  // would clobber the caret and undo stack. Typing itself already updates the
  // model, so this is a no-op for normal edits.
  useEffect(() => {
    const editor = editorRef.current;
    if (!editor) return;
    const model = editor.getModel();
    if (!model || model.getValue() === value) return;
    const selection = editor.getSelection();
    editor.executeEdits("external", [
      {
        range: model.getFullModelRange(),
        text: value,
        forceMoveMarkers: false,
      },
    ]);
    editor.pushUndoStop();
    if (selection) {
      editor.setSelection(model.validateRange(selection));
    }
    const position = editor.getPosition();
    if (position) editor.setPosition(model.validatePosition(position));
  }, [value]);

  const handleWrapperKeyDown = useCallback(
    (event: ReactKeyboardEvent<HTMLDivElement>) => {
      if (event.defaultPrevented) return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
        event.preventDefault();
        save();
      }
    },
    [save],
  );

  const options = useMemo<MonacoNS.editor.IStandaloneEditorConstructionOptions>(
    () => ({
      minimap: { enabled: false },
      fontSize: 13,
      lineHeight: 21,
      scrollBeyondLastLine: false,
      automaticLayout: true,
      padding: { top: 8, bottom: 8 },
      readOnly,
      tabSize: 2,
      fontFamily:
        "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, 'Liberation Mono', monospace",
      ariaLabel: `Contents of ${path.split("/").pop() ?? path}`,
    }),
    [readOnly, path],
  );

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: Monaco owns the focusable textarea; this only catches bubbled keys as a fallback.
    <div
      className={cn("h-full min-h-0 w-full", hidden && "hidden")}
      onKeyDown={handleWrapperKeyDown}
    >
      <Editor
        height="100%"
        width="100%"
        language={language}
        defaultValue={value}
        theme={theme}
        onChange={handleChange}
        onMount={handleMount}
        options={options}
      />
    </div>
  );
}

/**
 * Side-by-side, read-only comparison of an earlier version (left) with the
 * current text (right), highlighted like the editor.
 */
export function CodeDiff({
  path,
  original,
  modified,
}: {
  path: string;
  original: string;
  modified: string;
}) {
  const [theme, setTheme] = useState<string>(EDITOR_THEMES.light);
  useEffect(() => {
    const root = document.documentElement;
    const sync = () =>
      setTheme(
        root.classList.contains("dark")
          ? EDITOR_THEMES.dark
          : EDITOR_THEMES.light,
      );
    sync();
    const observer = new MutationObserver(sync);
    observer.observe(root, { attributes: true, attributeFilter: ["class"] });
    return () => observer.disconnect();
  }, []);

  return (
    <DiffEditor
      height="100%"
      width="100%"
      language={languageForPath(path)}
      original={original}
      modified={modified}
      theme={theme}
      options={{
        readOnly: true,
        originalEditable: false,
        renderSideBySide: true,
        minimap: { enabled: false },
        fontSize: 13,
        lineHeight: 21,
        scrollBeyondLastLine: false,
        automaticLayout: true,
        fontFamily:
          "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, 'Liberation Mono', monospace",
      }}
    />
  );
}
