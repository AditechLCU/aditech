import { describe, expect, it } from "vitest";
import en from "./locales/en";
import { LANGS, fill, resolveLang, translate } from ".";

describe("i18n", () => {
  it("has the 12 Aditech languages", () => {
    expect(LANGS.map((l) => l.code)).toEqual(["th", "en", "zh", "ja", "ko", "vi", "id", "es", "pt", "fr", "de", "ru"]);
  });
  it("picks the system language with sensible fallbacks", () => {
    expect(resolveLang("auto", ["th-TH"])).toBe("th");
    expect(resolveLang("auto", ["pt-BR"])).toBe("pt");
    expect(resolveLang("auto", ["ms-MY"])).toBe("id");
    expect(resolveLang("auto", ["uk-UA"])).toBe("ru");
    expect(resolveLang("auto", ["sw-KE"])).toBe("en");
    expect(resolveLang("de", ["th-TH"])).toBe("de");
  });
  it("fills placeholders and falls back to English", () => {
    expect(fill("{a} of {b}", { a: 1, b: 2 })).toBe("1 of 2");
    expect(translate("th", "queue.active", { n: 3 })).toBe("กำลังทำ 3 งาน");
    expect(translate("xx", "common.copy")).toBe("Copy");
  });
  it("every translation keeps the same placeholders as English", () => {
    const ph = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort().join(",");
    for (const l of LANGS) {
      for (const [k, v] of Object.entries(l.dict)) {
        expect(k in en, `${l.code}: unknown key ${k}`).toBe(true);
        expect(ph(v as string), `${l.code}: ${k}`).toBe(ph(en[k as keyof typeof en]));
      }
    }
  });
});
