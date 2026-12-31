import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import en from "./locales/en";
import th from "./locales/th";
import zh from "./locales/zh";
import ja from "./locales/ja";
import ko from "./locales/ko";
import vi from "./locales/vi";
import id from "./locales/id";
import es from "./locales/es";
import pt from "./locales/pt";
import fr from "./locales/fr";
import de from "./locales/de";
import ru from "./locales/ru";

export type Dict = Partial<Record<keyof typeof en, string>>;

/** Same 12 languages as every Aditech app, in the same order. */
export const LANGS: { code: string; name: string; dict: Dict }[] = [
  { code: "th", name: "ไทย", dict: th },
  { code: "en", name: "English", dict: en },
  { code: "zh", name: "简体中文", dict: zh },
  { code: "ja", name: "日本語", dict: ja },
  { code: "ko", name: "한국어", dict: ko },
  { code: "vi", name: "Tiếng Việt", dict: vi },
  { code: "id", name: "Bahasa Indonesia", dict: id },
  { code: "es", name: "Español", dict: es },
  { code: "pt", name: "Português", dict: pt },
  { code: "fr", name: "Français", dict: fr },
  { code: "de", name: "Deutsch", dict: de },
  { code: "ru", name: "Русский", dict: ru },
];

export type Key = keyof typeof en;

/** Picks the UI language from the system ("auto") or the saved choice. */
export function resolveLang(pref: string, nav: readonly string[] = navigator.languages ?? [navigator.language]): string {
  if (pref && pref !== "auto" && LANGS.some((l) => l.code === pref)) return pref;
  for (const raw of nav) {
    const base = raw.toLowerCase().split("-")[0];
    if (base === "ms") return "id";
    if (base === "uk" || base === "be") return "ru";
    if (LANGS.some((l) => l.code === base)) return base;
  }
  return "en";
}

/** Fills {name} placeholders. */
export function fill(s: string, vars?: Record<string, string | number>): string {
  if (!vars) return s;
  return s.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m));
}

export function translate(lang: string, key: Key, vars?: Record<string, string | number>): string {
  const d = LANGS.find((l) => l.code === lang)?.dict ?? en;
  return fill(d[key] ?? en[key] ?? key, vars);
}

interface Ctx {
  lang: string;
  pref: string;
  setPref: (p: string) => void;
  t: (key: Key, vars?: Record<string, string | number>) => string;
  locale: string;
}

const I18n = createContext<Ctx | null>(null);

export function I18nProvider({ children }: { children: ReactNode }) {
  const [pref, setPref] = useState<string>("auto");
  const lang = resolveLang(pref);
  useEffect(() => {
    document.documentElement.lang = lang;
  }, [lang]);
  const t = useCallback((key: Key, vars?: Record<string, string | number>) => translate(lang, key, vars), [lang]);
  const locale = lang === "zh" ? "zh-CN" : lang === "pt" ? "pt-BR" : lang;
  const value = useMemo(() => ({ lang, pref, setPref, t, locale }), [lang, pref, t, locale]);
  return <I18n.Provider value={value}>{children}</I18n.Provider>;
}

export function useI18n(): Ctx {
  const c = useContext(I18n);
  if (!c) throw new Error("useI18n outside provider");
  return c;
}
