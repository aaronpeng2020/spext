import { describe, expect, it } from "vitest";
import {
  canonicalBase64Len,
  decodeBase64UrlNoPad,
  ipKey,
  isId,
  parseVerString,
  tooFarAhead,
  VER_MAX,
} from "../src/codec";

describe("codec", () => {
  it("ids are 32 lowercase hex characters", () => {
    expect(isId("0123456789abcdef0123456789abcdef")).toBe(true);
    expect(isId("0123456789ABCDEF0123456789abcdef")).toBe(false);
    expect(isId("0123456789abcdef0123456789abcde")).toBe(false);
    expect(isId("0123456789abcdef0123456789abcdeg")).toBe(false);
    expect(isId(42)).toBe(false);
  });

  it("versions are decimal strings that keep all 64 bits", () => {
    expect(parseVerString("9223372036854775807")).toBe(VER_MAX);
    expect(parseVerString("18446744073709551615")).toBe(0xffff_ffff_ffff_ffffn);
    // 2^53 + 1 用 Number 表示不了
    expect(parseVerString("9007199254740993")).toBe(9007199254740993n);
    for (const bad of [
      "",
      "-1",
      "1e5",
      " 1",
      "1 ",
      "+1",
      "0x10",
      "18446744073709551616",
      "123456789012345678901",
    ]) {
      expect(parseVerString(bad), bad).toBeNull();
    }
    expect(parseVerString(1)).toBeNull();
    expect(parseVerString(null)).toBeNull();
  });

  it("the clock bound matches spext_sync::hlc::too_far_ahead", () => {
    const now = 1_000;
    const at = (ms: number) => BigInt(ms) << 16n;
    expect(tooFarAhead(at(now + 86_400_000), now)).toBe(false);
    expect(tooFarAhead(at(now + 86_400_000 + 1), now)).toBe(true);
    expect(tooFarAhead(VER_MAX, 1_780_000_000_000)).toBe(true);
  });

  it("only canonical padded standard base64 is accepted", () => {
    expect(canonicalBase64Len("")).toBe(0);
    expect(canonicalBase64Len("eA==")).toBe(1);
    expect(canonicalBase64Len("eHk=")).toBe(2);
    expect(canonicalBase64Len("eHl6")).toBe(3);
    expect(canonicalBase64Len("+/+/")).toBe(3);
    for (const bad of [
      "!!",
      "eA",
      "eA=",
      "eB==",
      "eHl=",
      "e===",
      "eA==eA==",
      "-_-_",
      "eA= =",
      " eA==",
    ]) {
      expect(canonicalBase64Len(bad), bad).toBeNull();
    }
  });

  it("bearer tokens are canonical base64url without padding", () => {
    const raw = new Uint8Array(32).map((_, i) => i * 7);
    const enc = btoa(String.fromCharCode(...raw))
      .replace(/\+/g, "-")
      .replace(/\//g, "_")
      .replace(/=+$/, "");
    expect(enc.length).toBe(43);
    expect(decodeBase64UrlNoPad(enc)).toEqual(raw);
    expect(decodeBase64UrlNoPad(enc + "=")).toBeNull();
    expect(decodeBase64UrlNoPad(enc.replace(/-/g, "+"))).toEqual(
      enc.includes("-") ? null : raw,
    );
    // 最后一个字符的低两位必须是 0
    const last = enc.charAt(42);
    const alt =
      "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    const bumped = alt.charAt(alt.indexOf(last) | 1);
    expect(decodeBase64UrlNoPad(enc.slice(0, 42) + bumped)).toBeNull();
    expect(decodeBase64UrlNoPad("A")).toBeNull();
  });

  it("rate-limit keys group IPv6 by /64 and unwrap IPv4-mapped addresses", () => {
    expect(ipKey("203.0.113.9")).toBe("203.0.113.9");
    expect(ipKey("2001:db8:1:2:3:4:5:6")).toBe("2001:0db8:0001:0002::/64");
    expect(ipKey("2001:db8:1:2::9")).toBe("2001:0db8:0001:0002::/64");
    expect(ipKey("2001:DB8:1:2:ffff::1")).toBe("2001:0db8:0001:0002::/64");
    expect(ipKey("::1")).toBe("0000:0000:0000:0000::/64");
    expect(ipKey("::ffff:192.0.2.1")).toBe("192.0.2.1");
    expect(ipKey("fe80::1%en0")).toBe("fe80:0000:0000:0000::/64");
    expect(ipKey("garbage:::")).toBe("garbage:::");
  });
});
