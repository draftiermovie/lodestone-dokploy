import type * as MonacoNS from "monaco-editor";

/**
 * Skript (`.sk`) syntax highlighting for Monaco. The scopes and colours follow
 * the skUnity Sublime Text / Sk-VSC Skript highlighter (default "Sk-VSC"
 * theme): bold events, italic effects, purple control words, red variables,
 * green strings, coral numbers, amber types and cyan brackets. Minecraft
 * colour codes in strings (`&c`, `§a`, `<red>`) get their own colour, and the
 * text after them takes that colour too.
 */

type Rule = MonacoNS.languages.IMonarchLanguageRule;

/** Minecraft colour code → in-game colour (dark editor) / readable on white. */
const COLOR_CODES: Record<string, { dark: string; light: string }> = {
  "0": { dark: "4d4d4d", light: "000000" },
  "1": { dark: "2b44ff", light: "1f35d6" },
  "2": { dark: "00b020", light: "008a19" },
  "3": { dark: "009c97", light: "007f7b" },
  "4": { dark: "ad0000", light: "ad0000" },
  "5": { dark: "e600b8", light: "b8008f" },
  "6": { dark: "ff9d0a", light: "c97800" },
  "7": { dark: "a6a6a6", light: "777777" },
  "8": { dark: "666666", light: "555555" },
  "9": { dark: "0077ff", light: "0062d1" },
  a: { dark: "51ff00", light: "2f9e00" },
  b: { dark: "00ffff", light: "009fa8" },
  c: { dark: "ff4747", light: "e02020" },
  d: { dark: "ff3686", light: "d81b6a" },
  e: { dark: "fff530", light: "a89a00" },
  f: { dark: "ffffff", light: "8a8a8a" },
};

/** Named colour tags such as `<red>` (Skript and MiniMessage). */
const NAMED_COLORS: Record<string, string> = {
  black: "0",
  dark_blue: "1",
  dark_green: "2",
  dark_aqua: "3",
  dark_cyan: "3",
  dark_red: "4",
  dark_purple: "5",
  purple: "5",
  gold: "6",
  orange: "6",
  gray: "7",
  grey: "7",
  light_gray: "7",
  light_grey: "7",
  dark_gray: "8",
  dark_grey: "8",
  blue: "9",
  light_blue: "9",
  green: "a",
  lime: "a",
  light_green: "a",
  aqua: "b",
  cyan: "b",
  light_cyan: "b",
  light_aqua: "b",
  red: "c",
  light_red: "c",
  light_purple: "d",
  pink: "d",
  magenta: "d",
  yellow: "e",
  white: "f",
};

const CONTROL = [
  "else if",
  "else",
  "if",
  "loop",
  "while",
  "return",
  "continue",
  "then",
  "function",
];

/** Words that end or cancel execution (red, like Sk-VSC's `keyword.stop`). */
const STOP_WORDS = ["stop", "exit", "cancel", "break", "escape"];

const EFFECTS = [
  "send",
  "message",
  "broadcast",
  "set",
  "add",
  "remove",
  "delete",
  "clear",
  "reset",
  "give",
  "teleport",
  "kill",
  "spawn",
  "execute",
  "make",
  "cancel",
  "uncancel",
  "apply",
  "play",
  "open",
  "close",
  "kick",
  "ban",
  "unban",
  "heal",
  "feed",
  "damage",
  "ignite",
  "extinguish",
  "push",
  "wait",
  "drop",
  "equip",
  "enchant",
  "disenchant",
  "strike",
  "create",
  "log",
  "load",
  "unload",
  "sort",
  "shoot",
  "replace",
  "toggle",
  "show",
  "hide",
  "force",
  "launch",
  "op",
  "deop",
  "increase",
  "decrease",
];

const OPERATOR_WORDS = [
  "is not",
  "isn't",
  "is",
  "are not",
  "aren't",
  "are",
  "was",
  "were",
  "has",
  "have",
  "doesn't have",
  "does not have",
  "contains",
  "contain",
  "does not contain",
  "doesn't contain",
  "and",
  "or",
  "not",
];

/** Linking words, dimmer purple (Sk-VSC's `keyword.control.others`). */
const LINK_WORDS = ["to", "from", "in", "of", "by", "with", "at", "for"];

const COMMAND_ENTRIES = [
  "trigger",
  "permission message",
  "permission",
  "usage",
  "aliases",
  "description",
  "executable by",
  "cooldown message",
  "cooldown bypass",
  "cooldown storage",
  "cooldown",
  "prefix",
];

const TIME_UNITS =
  "(?:real\\s+|mc\\s+|minecraft\\s+)?(?:ticks?|seconds?|minutes?|hours?|days?|weeks?|months?|years?)";

function words(list: string[]) {
  return list.map((word) => word.replace(/\s+/g, "\\s+")).join("|");
}

/** Rules for text inside a string coloured by `code` (`default` = none). */
function stringState(code: string): Rule[] {
  const text = code === "default" ? "string" : `string.color.${code}`;
  const formats: Rule[] = ["k", "l", "m", "n", "o"].map((key) => [
    new RegExp(`[&§]${key}`),
    `colorcode.${key}`,
  ]);
  const colorSwitches: Rule[] = Object.keys(COLOR_CODES).map((key) => [
    new RegExp(`[&§]${key}`),
    { token: `colorcode.${key}`, switchTo: `@string_${key}` },
  ]);
  const namedSwitches: Rule[] = Object.entries(NAMED_COLORS).map(
    ([name, key]) => [
      new RegExp(`<${name}>`),
      { token: `colorcode.${key}`, switchTo: `@string_${key}` },
    ],
  );
  return [
    [/""/, "string.escape"],
    [/"/, { token: "string", next: "@pop" }],
    [/\|\||%nl%|%newline%/, "string.newline"],
    [/\{@[^}]*\}/, "string.options"],
    [/%/, { token: "string.variable", next: "@stringInterpolation" }],
    ...colorSwitches,
    [/[&§]r|<reset>/, { token: "colorcode.r", switchTo: "@string_default" }],
    ...formats,
    [/&#[0-9a-f]{6}|<#[0-9a-f]{6}>/, "colorcode.hex"],
    ...namedSwitches,
    [/<\/?[a-z_]+(?::[^>]*)?>/, "tag"],
    [/[^"%&§<|{]+/, text],
    [/./, text],
  ];
}

export const SKRIPT_LANGUAGE: MonacoNS.languages.IMonarchLanguage = {
  ignoreCase: true,
  tokenPostfix: ".skript",
  tokenizer: {
    root: [
      // Structures and events start at the beginning of a line.
      [
        /^(on|every)(\s+)([^:#]+)(:)/,
        ["keyword.section", "", "keyword.section", "border"],
      ],
      [
        /^(command)(\s+)(\/?[\w:.-]+)/,
        ["keyword.command", "", "keyword.command"],
      ],
      [/^(function)(\s+)(\w+)/, ["keyword.control", "", "expression.call"]],
      [
        /^(options|variables|aliases|import)(\s*)(:)/,
        ["keyword.options", "", "border"],
      ],
      [
        new RegExp(`^(\\s+)(${words(COMMAND_ENTRIES)})(\\s*:)`),
        ["", "keyword.section.meta", "border"],
      ],
      { include: "@statement" },
    ],
    statement: [
      [/#!!.*$/, "comment.important.two"],
      [/#!.*$/, "comment.important"],
      [/#(?!#).*$/, "comment"],
      [/"/, { token: "string", next: "@string_default" }],
      [/\{@/, { token: "string.options", next: "@option" }],
      [/\{/, { token: "variable", next: "@variable" }],
      // Colour codes also appear unquoted, e.g. in option values.
      [/[&§]([0-9a-fk-or])/, { token: "colorcode.$1" }],
      [/&#[0-9a-f]{6}/, "colorcode.hex"],
      [/(<)([^<>\s]+)(>)/, ["border", "type", "border"]],
      [/(::)(\s*)([a-z]+)/, ["border", "", "type"]],
      [
        /\b(?:text|string|number|integer|player|offline ?player|item ?type|item|location|world|entity|boolean|timespan|object|block|inventory|int|long|byte|double|float)s?(?=\s*[,)])/,
        "type",
      ],
      [new RegExp(`\\b(?:${words(STOP_WORDS)})\\b`), "keyword.stop"],
      [new RegExp(`\\b(?:${words(CONTROL)})\\b`), "keyword.control"],
      [new RegExp(`^\\s*(?:${words(EFFECTS)})\\b`), "keyword.effect"],
      [new RegExp(`\\b(?:${words(OPERATOR_WORDS)})\\b`), "keyword.control"],
      [new RegExp(`\\b(?:${words(LINK_WORDS)})\\b`), "keyword.control.others"],
      [/\b(?:event|loop|past|future)-[\w-]+\b/, "keyword.loopobjects"],
      [
        /\b(?:arg(?:ument)?(?:-\d+)?|player|victim|attacker|target|executor|console|sender|shooter|projectile)\b/,
        "entity.playerobjects",
      ],
      [/\b(?:true|yes|on)\b/, "boolean.true"],
      [/\b(?:false|no|off|none|null|nothing)\b/, "boolean.false"],
      [
        new RegExp(`(\\d+(?:\\.\\d+)?)(\\s+)(${TIME_UNITS})\\b`),
        ["number", "", "time"],
      ],
      [/\b(?:now)\b|\b\d+(?:\.\d+)?\b/, "number"],
      [/\w+(?=\()/, "expression.call"],
      [/[=<>!+\-*/]+/, "operator"],
      [/::|[()[\],:\\]/, "border"],
    ],
    stringInterpolation: [
      [/%/, { token: "string.variable", next: "@pop" }],
      [/\{/, { token: "variable", next: "@variable" }],
      [/[^%{]+/, "string.variable"],
    ],
    variable: [
      [/\}/, { token: "variable", next: "@pop" }],
      [/%/, { token: "variable.external", next: "@interpolation" }],
      [/::|[*.-]/, "variable.parameter"],
      [/[^}%:*.-]+/, "variable.name"],
    ],
    option: [
      [/\}/, { token: "string.options", next: "@pop" }],
      [/[^}]+/, "string.options"],
    ],
    interpolation: [
      [/%/, { token: "variable.external", next: "@pop" }],
      [/"/, { token: "string", next: "@string_default" }],
      [/\{@/, { token: "string.options", next: "@option" }],
      [/\{/, { token: "variable", next: "@variable" }],
      [/[^%"{]+/, "variable.external"],
    ],
    string_default: stringState("default"),
    ...Object.fromEntries(
      Object.keys(COLOR_CODES).map((key) => [
        `string_${key}`,
        stringState(key),
      ]),
    ),
  },
};

type ThemeRule = MonacoNS.editor.ITokenThemeRule;

/**
 * Colours of the default Sk-VSC theme (dark), and darker counterparts that
 * stay readable on a white background.
 */
const PALETTE = {
  dark: {
    plain: "d6d6d6",
    comment: "5f5f5f",
    important: "dd5855",
    importantTwo: "5d8a3b",
    section: "e3e3e3",
    sectionMeta: "dbdbdb",
    control: "d885fc",
    others: "ba6de3",
    operator: "bdff4a",
    effect: "ededed",
    stop: "dd5855",
    command: "ffffff",
    options: "f0f0f0",
    string: "c3e88d",
    stringVariable: "e5f8ff",
    stringOptions: "ffffff",
    newline: "ff3d3d",
    variable: "f8516d",
    variableName: "ffffff",
    external: "fff952",
    players: "f9ff8f",
    loopObjects: "ffc94c",
    number: "f77669",
    time: "ffffff",
    types: "ffbc2b",
    border: "2bdfff",
    expression: "ededed",
    boolTrue: "55ff55",
    boolFalse: "ff5555",
    format: "ffffff",
  },
  light: {
    plain: "383a42",
    comment: "8a8a8a",
    important: "c0362c",
    importantTwo: "4b7a2a",
    section: "1f2328",
    sectionMeta: "4a4f57",
    control: "9b30c9",
    others: "8a4fb0",
    operator: "4d8a00",
    effect: "2f3337",
    stop: "c0362c",
    command: "000000",
    options: "1f2328",
    string: "4f8a10",
    stringVariable: "2b6a8f",
    stringOptions: "1f2328",
    newline: "d02020",
    variable: "d6334e",
    variableName: "1f2328",
    external: "a07800",
    players: "8a7a00",
    loopObjects: "b07800",
    number: "d4472f",
    time: "1f2328",
    types: "c27a00",
    border: "0088aa",
    expression: "2f3337",
    boolTrue: "1f9e1f",
    boolFalse: "d02020",
    format: "1f2328",
  },
};

function skriptRules(mode: "dark" | "light"): ThemeRule[] {
  const c = PALETTE[mode];
  const rule = (token: string, foreground: string, fontStyle = "") => ({
    token: `${token}.skript`,
    foreground,
    fontStyle,
  });
  const rules: ThemeRule[] = [
    // Text no rule matched (Monarch's default token).
    rule("source", c.plain),
    rule("comment", c.comment, "italic"),
    rule("comment.important", c.important, "italic"),
    rule("comment.important.two", c.importantTwo, "italic"),
    rule("keyword.section", c.section, "bold"),
    rule("keyword.section.meta", c.sectionMeta, "italic"),
    rule("keyword.command", c.command, "bold italic"),
    rule("keyword.options", c.options, "bold italic"),
    rule("keyword.control", c.control, "bold italic"),
    rule("keyword.control.others", c.others),
    rule("keyword.stop", c.stop, "italic"),
    rule("keyword.effect", c.effect, "italic"),
    rule("keyword.loopobjects", c.loopObjects),
    rule("entity.playerobjects", c.players, "italic bold"),
    rule("expression.call", c.expression, "italic"),
    rule("operator", c.operator),
    rule("border", c.border, "italic"),
    rule("type", c.types),
    rule("boolean.true", c.boolTrue, "bold italic"),
    rule("boolean.false", c.boolFalse, "bold italic"),
    rule("number", c.number, "italic bold"),
    rule("time", c.time, "italic bold"),
    rule("variable", c.variable),
    rule("variable.parameter", c.variable, "italic"),
    rule("variable.name", c.variableName),
    rule("variable.external", c.external, "italic"),
    rule("string", c.string),
    rule("string.variable", c.stringVariable, "italic"),
    rule("string.options", c.stringOptions, "italic bold"),
    rule("string.newline", c.newline, "bold"),
    rule("string.escape", c.stringVariable),
    rule("tag", c.border),
    rule("colorcode.hex", c.border, "bold"),
    rule("colorcode.r", c.format),
    rule("colorcode.l", c.format, "bold"),
    rule("colorcode.m", c.format, "strikethrough"),
    rule("colorcode.n", c.format, "underline"),
    rule("colorcode.o", c.format, "italic"),
    rule("colorcode.k", c.format, "bold italic"),
  ];
  for (const [key, colors] of Object.entries(COLOR_CODES)) {
    const color = colors[mode];
    rules.push(
      rule(`colorcode.${key}`, color, "bold"),
      rule(`string.color.${key}`, color),
    );
  }
  return rules;
}

export const EDITOR_THEMES = {
  light: "lodestone-light",
  dark: "lodestone-dark",
} as const;

/** Define the editor themes: Monaco's defaults plus the Skript colours. */
export function defineEditorThemes(monaco: typeof MonacoNS) {
  monaco.editor.defineTheme(EDITOR_THEMES.light, {
    base: "vs",
    inherit: true,
    rules: skriptRules("light"),
    colors: {},
  });
  monaco.editor.defineTheme(EDITOR_THEMES.dark, {
    base: "vs-dark",
    inherit: true,
    rules: skriptRules("dark"),
    colors: {},
  });
}
