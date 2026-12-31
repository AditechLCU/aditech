import { describe, expect, it } from "vitest";
import { b64decode, b64encode, caseFns, diffLines, hexToRgb, hslToRgb, jsonError, jsonFormat, jsonMinify, jsonToYaml, jwtDecode, md5, regexMatches, rgbToHex, rgbToHsl, sha, yamlToJson } from "./devtools";

describe("devtools", () => {
  it("json", () => {
    expect(jsonMinify('{ "a": [1, 2] }')).toBe('{"a":[1,2]}');
    expect(jsonFormat('{"a":1}')).toBe('{\n  "a": 1\n}');
    expect(jsonError('{"a":1}')).toBe("");
    expect(jsonError('{"a":}')).not.toBe("");
  });
  it("yaml round trip", () => {
    const y = jsonToYaml('{"name":"AllConvert","list":[1,2]}');
    expect(y).toContain("name: AllConvert");
    expect(JSON.parse(yamlToJson(y))).toEqual({ name: "AllConvert", list: [1, 2] });
  });
  it("base64 with Thai", () => {
    expect(b64encode("สวัสดี")).toBe("4Liq4Lin4Lix4Liq4LiU4Li1");
    expect(b64decode("4Liq4Lin4Lix4Liq4LiU4Li1")).toBe("สวัสดี");
  });
  it("hashes", async () => {
    expect(md5("")).toBe("d41d8cd98f00b204e9800998ecf8427e");
    expect(md5("The quick brown fox jumps over the lazy dog")).toBe("9e107d9d372bb6826bd81d3542a419d6");
    expect(md5("a".repeat(1000))).toBe("cabe45dcc9ae5b66ba86600cca6b8ba8");
    expect(await sha("SHA-256", "abc")).toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
  });
  it("colours", () => {
    expect(hexToRgb("#d4a72c")).toEqual([212, 167, 44]);
    expect(rgbToHex(212, 167, 44)).toBe("#d4a72c");
    expect(hslToRgb(...rgbToHsl(212, 167, 44)).map((v, i) => Math.abs(v - [212, 167, 44][i]) <= 2)).toEqual([true, true, true]);
  });
  it("case + diff + regex + jwt", () => {
    expect(caseFns.snake("helloBigWorld")).toBe("hello_big_world");
    expect(caseFns.camel("hello big world")).toBe("helloBigWorld");
    expect(diffLines("a\nb\nc", "a\nx\nc").map((d) => d.kind)).toEqual(["same", "del", "add", "same"]);
    expect(regexMatches("(\\d+)", "", "a1 b22").map((m) => m.groups[0])).toEqual(["1", "22"]);
    const tok = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIiwiZXhwIjoxNzAwMDAwMDAwfQ.x";
    const j = jwtDecode(tok);
    expect((j.payload as { sub: string }).sub).toBe("1");
    expect(j.expires).toBe("2023-11-14T22:13:20.000Z");
  });
});
