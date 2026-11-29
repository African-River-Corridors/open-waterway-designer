// Roads and bridges on the map: the pure helpers, no browser.
// Run: node --test e2e/roads.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { ROAD_CLASSES, roadClass, roadLabel, roadWidth } from "../src/lib/roads.ts";
import { BRIDGE_BANK_M, BRIDGE_DECK_M, BRIDGE_PIER_SPACING_M, bridgeCard, bridgeEnds, bridgeLabel, bridgeModel, bridgeSpan, roadsAlone } from "../src/lib/bridges.ts";
import { PLACE_BLOCK_NOTE, cardRows } from "../src/lib/features.ts";

/** Metres in a degree of longitude and of latitude on the WGS 84 ellipsoid, by the standard series (not the
 * closed form the app uses), so the tests check the app against an independent measure. */
const perDegree = (lat) => {
  const f = (lat * Math.PI) / 180;
  return [111_412.84 * Math.cos(f) - 93.5 * Math.cos(3 * f) + 0.118 * Math.cos(5 * f), 111_132.92 - 559.82 * Math.cos(2 * f) + 1.175 * Math.cos(4 * f) - 0.0023 * Math.cos(6 * f)];
};
/** Metres east and north of a point to longitude and latitude, and back. */
const off = (at, e, n) => [at[0] + e / perDegree(at[1])[0], at[1] + n / perDegree(at[1])[1]];
const along = (at, p) => [(p[0] - at[0]) * perDegree(at[1])[0], (p[1] - at[1]) * perDegree(at[1])[1]];
const centre = (ring) => {
  const r = ring.slice(0, -1);
  return [r.reduce((a, p) => a + p[0], 0) / r.length, r.reduce((a, p) => a + p[1], 0) / r.length];
};

describe("roads on the map", () => {
  it("class a road by its highway tag: main roads widest, tracks narrowest, an unknown tag local", () => {
    assert.deepEqual(ROAD_CLASSES, ["main", "minor", "local", "track"]);
    assert.equal(roadClass("trunk"), "main");
    assert.equal(roadClass("primary_link"), "main");
    assert.equal(roadClass("secondary"), "minor");
    assert.equal(roadClass("tertiary"), "minor");
    assert.equal(roadClass("residential"), "local");
    assert.equal(roadClass("unclassified"), "local");
    assert.equal(roadClass("track"), "track");
    assert.equal(roadClass("path"), "track");
    assert.equal(roadClass(undefined), "local");
    assert.equal(roadClass("something new"), "local");
    for (const z of [10, 14, 17]) assert.ok(roadWidth("main", z) > roadWidth("minor", z) && roadWidth("minor", z) > roadWidth("local", z) && roadWidth("local", z) > roadWidth("track", z), `zoom ${z}`);
  });
  it("label a road by its name, else its ref; none when it has neither", () => {
    assert.equal(roadLabel({ name: "Mill Road", ref: "R1" }), "Mill Road");
    assert.equal(roadLabel({ ref: "N9" }), "N9");
    assert.equal(roadLabel({ name: "  " }), "");
    assert.equal(roadLabel({}), "");
  });
});

describe("a bridge's placeholder model", () => {
  const at = [-3, 5.43];
  it("has a deck at its level across the river, two abutments, and piers every 30 m down to the ground", () => {
    assert.equal(BRIDGE_PIER_SPACING_M, 30);
    const ends = [off(at, 0, -60), off(at, 0, 60)];
    const m = bridgeModel(ends, 8, 36);
    assert.equal(m.deck.top_m, 36);
    assert.equal(m.deck.base_m, 36 - BRIDGE_DECK_M);
    assert.equal(m.deck.ring.length, 5);
    assert.equal(m.abutments.length, 2);
    for (const a of m.abutments) {
      assert.equal(a.top_m, 36 - BRIDGE_DECK_M, "an abutment stands up to the deck's underside");
      assert.equal(a.base_m, null, "from the ground");
    }
    // 120 m long: piers at 30, 60 and 90 m from the south end; none nearer an end than half a span.
    assert.equal(m.piers.length, 3);
    const north = m.piers.map((p) => Math.round(along(ends[0], centre(p.ring))[1]));
    assert.deepEqual(north, [30, 60, 90]);
    for (const p of m.piers) {
      assert.equal(p.top_m, 36 - BRIDGE_DECK_M);
      assert.equal(p.base_m, null);
    }
    // The deck runs end to end: its corners are 60 m north and south of the middle.
    const ys = m.deck.ring.map((p) => Math.round(along(at, p)[1]));
    assert.equal(Math.max(...ys), 60);
    assert.equal(Math.min(...ys), -60);
    assert.equal(m.note, PLACE_BLOCK_NOTE);
  });
  it("draws a short bridge with no pier, and one with no deck level flat", () => {
    const m = bridgeModel([off(at, -10, 0), off(at, 10, 0)], 6, 20);
    assert.equal(m.piers.length, 0);
    const flat = bridgeModel([off(at, -50, 0), off(at, 50, 0)], 6, null);
    assert.equal(flat.deck.top_m, null);
    assert.equal(flat.piers.length, 2, "100 m long: piers at 30 and 60 m; 90 m is nearer the far end than half a span");
  });
  it("finds a place's ends from its middle, bearing and length", () => {
    const [a, b] = bridgeEnds(at, 90, 100);
    assert.deepEqual(along(at, a).map(Math.round), [-50, 0]);
    assert.deepEqual(along(at, b).map(Math.round), [50, 0]);
  });
  it("is labelled with its name, or Bridge, and its deck level", () => {
    assert.equal(bridgeLabel("Mill Road", 12.345), "Mill Road · deck 12.3 m");
    assert.equal(bridgeLabel("", 9), "Bridge · deck 9.0 m");
    assert.equal(bridgeLabel("Mill Road", null), "Mill Road");
  });
});

describe("a bridge's card", () => {
  const base = { fid: 0, id: "1", kind: "", lon_lat: [-3, 5.43], area_m2: null, confidence: null, ground_m: 10 };
  it("gives the clearance from the pool water to the underside of the deck, the check read first", () => {
    const rows = cardRows({ ...base, input: "points_of_interest", name: "Weir Lane Bridge", kind: "bridge", properties: { kind: "bridge", deck_level_m: 12, length_m: 640, width_m: 8 }, bridge: { deck_level_m: 12, deck_from: "the places file", underside_m: 10.5, pool: 1, water_level_m: 8, clearance_m: 2.5 } });
    const at = rows.findIndex(([k]) => k === "Clearance under the deck");
    assert.ok(at >= 0, JSON.stringify(rows));
    assert.equal(rows[at][1], "2.50 m over pool 1 (water at 8.00 m)");
    assert.ok(at <= 2, "near the top of the card");
    assert.deepEqual(rows.find(([k]) => k === "Deck level"), ["Deck level", "12.00 m (from the places file)"]);
    assert.deepEqual(rows.find(([k]) => k === "Underside of the deck"), ["Underside of the deck", "10.50 m"]);
    assert.deepEqual(rows.find(([k]) => k === "Model"), ["Model", PLACE_BLOCK_NOTE]);
  });
  it("says when the deck is under the pool water, and gives no clearance with no pools", () => {
    const under = cardRows({ ...base, input: "roads", name: "Mill Road", properties: { highway: "secondary", bridge: "yes" }, bridge: { deck_level_m: 10, deck_from: "the ground at the road's two ends", underside_m: 8.5, pool: 2, water_level_m: 10, clearance_m: -1.5 } });
    assert.deepEqual(under.find(([k]) => k === "Clearance under the deck"), ["Clearance under the deck", "none: the underside is 1.50 m under pool 2 (water at 10.00 m)"]);
    assert.deepEqual(under.find(([k]) => k === "Model"), ["Model", PLACE_BLOCK_NOTE]);
    const dry = cardRows({ ...base, input: "roads", name: "Mill Road", properties: {}, bridge: { deck_level_m: 10, deck_from: "x", underside_m: 8.5, pool: null, water_level_m: null, clearance_m: null } });
    assert.equal(dry.find(([k]) => k === "Clearance under the deck"), undefined);
    const unknown = cardRows({ ...base, input: "roads", name: "Mill Road", properties: {}, bridge: { deck_level_m: null, deck_from: "x", underside_m: null, pool: null, water_level_m: null, clearance_m: null } });
    assert.deepEqual(unknown.find(([k]) => k === "Deck level"), ["Deck level", "unknown: no terrain under the road's ends"]);
  });
});

describe("a bridge spans the river", () => {
  // A synthetic river 300 m wide, flowing east: water from 150 m south to 150 m north of `at`.
  const at = [-3, 5.43];
  const river = [[[off(at, -2000, -150), off(at, 2000, -150), off(at, 2000, 150), off(at, -2000, 150), off(at, -2000, -150)]]];
  const north = (p) => along(at, p)[1];
  const near = (a, b, tol, what) => assert.ok(Math.abs(a - b) < tol, `${what}: ${a} against ${b}`);

  it("lengthens a short bridge place to the river plus 10 m onto each bank, centred on the water", () => {
    assert.equal(BRIDGE_BANK_M, 10);
    // 120 m long, its middle 40 m north of the river's middle: the deck runs bank to bank and 10 m on.
    const s = bridgeSpan(bridgeEnds(off(at, 0, 40), 0, 120), river);
    near(s.river_width_m, 300, 0.5, "the river width");
    near(s.length_m, 320, 0.5, "the deck length");
    near(s.given_m, 120, 1e-6, "the given length");
    assert.equal(s.spanned, true);
    near(north(s.ends[0]), -160, 0.5, "the south end");
    near(north(s.ends[1]), 160, 0.5, "the north end");
    near(s.water[0], 10, 0.5, "the water starts 10 m along");
    near(s.water[1], 310, 0.5, "and ends 10 m short of the far end");
  });
  it("puts the piers at the fixed spacing inside the water, and the abutments on the banks", () => {
    const s = bridgeSpan(bridgeEnds(at, 0, 120), river);
    const m = bridgeModel(s.ends, 8, 36, s.water);
    // 300 m of water at 30 m: nine piers, centred, none in the water's last half span.
    assert.equal(m.piers.length, 9);
    const ys = m.piers.map((p) => Math.round(north(centre(p.ring))) + 0);
    assert.deepEqual(ys, [-120, -90, -60, -30, 0, 30, 60, 90, 120]);
    for (const a of m.abutments) assert.ok(Math.abs(north(centre(a.ring))) > 150, "an abutment stands on a bank");
  });
  it("keeps a long bridge's length, and leaves a bridge with no water under it alone", () => {
    const long = bridgeSpan(bridgeEnds(at, 0, 400), river);
    near(long.length_m, 400, 1e-6, "the deck length");
    assert.equal(long.spanned, false);
    near(long.river_width_m, 300, 0.5, "the river width");
    near(north(long.ends[0]), -200, 0.5, "the south end");
    near(long.water[0], 50, 0.5, "the water starts 50 m along");
    const dry = bridgeSpan(bridgeEnds(off(at, 0, 400), 0, 120), river);
    near(dry.length_m, 120, 1e-6, "the deck length");
    assert.equal(dry.river_width_m, null);
    assert.equal(dry.water, null);
    const none = bridgeSpan(bridgeEnds(at, 0, 120), []);
    near(none.length_m, 120, 1e-6, "the deck length");
    assert.equal(none.river_width_m, null);
  });
  it("measures the river along the bridge's bearing", () => {
    const s = bridgeSpan(bridgeEnds(at, 30, 100), river);
    near(s.river_width_m, 300 / Math.cos(Math.PI / 6), 0.5, "the river width along a 30° bearing");
    near(s.length_m, 300 / Math.cos(Math.PI / 6) + 20, 0.5, "the deck length");
  });
  it("spans a short road bridge too, and keeps a long road bridge's own line", () => {
    const short = bridgeSpan([off(at, 0, -100), off(at, 0, 100)], river);
    near(short.length_m, 320, 0.5, "the deck length");
    const line = [off(at, 0, -400), off(at, 0, 400)];
    const long = bridgeSpan(line, river);
    assert.deepEqual(long.ends, line);
    near(long.length_m, 800, 0.5, "the road's own length");
  });
  it("draws one bridge where a bridge place and a bridge road meet at one crossing", () => {
    const place = bridgeSpan(bridgeEnds(at, 0, 120), river);
    const road = bridgeSpan([off(at, 5, -400), off(at, 5, 400)], river);
    const other = bridgeSpan([off(at, 600, -400), off(at, 600, 400)], river);
    assert.deepEqual(roadsAlone([place], [road, other]), [false, true], "the road at the place's crossing is the place's bridge; the other stands alone");
    assert.deepEqual(roadsAlone([], [road, other]), [true, true]);
  });
  it("gives the river width under the bridge and the deck length on its card", () => {
    const base = { fid: 0, id: "1", lon_lat: at, area_m2: null, confidence: null, ground_m: 10, input: "points_of_interest", name: "Old Ford", kind: "bridge" };
    const check = { deck_level_m: 12, deck_from: "the places file", underside_m: 10.5, pool: null, water_level_m: null, clearance_m: null };
    const rows = cardRows({ ...base, properties: { kind: "bridge", length_m: 120, width_m: 8 }, bridge: { ...check, river_width_m: 300, deck_length_m: 320, deck_spanned: true } });
    assert.deepEqual(rows.find(([k]) => k === "River width under the bridge"), ["River width under the bridge", "300.0 m"]);
    assert.deepEqual(rows.find(([k]) => k === "Deck length"), ["Deck length", "320.0 m (the river and 10 m onto each bank)"]);
    const long = cardRows({ ...base, properties: {}, bridge: { ...check, river_width_m: 300, deck_length_m: 400, deck_spanned: false } });
    assert.deepEqual(long.find(([k]) => k === "Deck length"), ["Deck length", "400.0 m (as given)"]);
    const dry = cardRows({ ...base, properties: {}, bridge: { ...check, river_width_m: null, deck_length_m: 120, deck_spanned: false } });
    assert.deepEqual(dry.find(([k]) => k === "River width under the bridge"), ["River width under the bridge", "unknown: no river polygon under the deck"]);
  });
});

describe("a bridge's lengths read true", () => {
  // Near 5 degrees latitude a degree of latitude is about 110,580 m, not the 111,320 m of a degree of
  // longitude at the equator: a flat factor reads a north-south bridge about 0.7% long.
  const at = [-3, 5.43];
  const river = [[[off(at, -2000, -28), off(at, 2000, -28), off(at, 2000, 28), off(at, -2000, 28), off(at, -2000, -28)]]];
  const within = (got, want, what) => assert.ok(Math.abs(got - want) <= want * 0.001, `${what}: ${got} against ${want} (0.1%)`);

  it("measures a 700 m bridge at about 5 degrees as 700 m, along any bearing", () => {
    for (const [e, n] of [[0, 350], [350, 0], [247.5, 247.5]]) {
      const s = bridgeSpan([off(at, -e, -n), off(at, e, n)], []);
      within(s.length_m, 700, `the deck length, ${e} m east and ${n} m north`);
      within(s.given_m, 700, "the given length");
    }
    const s = bridgeSpan([off(at, 0, -350), off(at, 0, 350)], river);
    within(s.river_width_m, 56, "the river width");
    within(s.water[0], 322, "the water starts");
  });
  it("puts a place's ends and its model's deck at their true distance", () => {
    for (const bearing of [0, 90, 45]) {
      const [a, b] = bridgeEnds(at, bearing, 700);
      const [e, n] = along(a, b);
      within(Math.hypot(e, n), 700, `the ends, bearing ${bearing}`);
    }
    const m = bridgeModel([off(at, 0, -60), off(at, 0, 60)], 8, 36);
    const ys = m.deck.ring.map((p) => along(at, p)[1]);
    within(Math.max(...ys) - Math.min(...ys), 120, "the deck from end to end");
  });
});

describe("a bridge's card gives every part and its spans", () => {
  const at = [-3, 5.43];
  // Two channels, 56 m and 300 m wide, either side of an island.
  const river = [
    [[off(at, -2000, -28), off(at, 2000, -28), off(at, 2000, 28), off(at, -2000, 28), off(at, -2000, -28)]],
    [[off(at, -2000, 400), off(at, 2000, 400), off(at, 2000, 700), off(at, -2000, 700), off(at, -2000, 400)]],
  ];
  const base = { fid: 0, id: "1", lon_lat: at, area_m2: null, confidence: null, ground_m: 10, input: "roads", name: "Mill Road", kind: "" };
  const check = { deck_level_m: 12, deck_from: "the ground at the road's two ends", underside_m: 10.5, pool: null, water_level_m: null, clearance_m: null };
  const row = (rows, k) => rows.find(([key]) => key === k)?.[1];

  it("lists each part of a road with several bridge parts, and their total", () => {
    const one = bridgeSpan([off(at, 0, -50), off(at, 0, 50)], river);
    const two = bridgeSpan([off(at, 0, 500), off(at, 0, 600)], river);
    const rows = cardRows({ ...base, properties: {}, bridge: { ...check, ...bridgeCard([one, two]) } });
    assert.match(row(rows, "Deck length"), /^(419|420|421)\.\d m in 2 parts$/, JSON.stringify(rows));
    assert.match(row(rows, "Part 1"), /^100\.\d m \(as given\) over 5\d\.\d m of river; spans up to 28\.\d m in the water, up to 5\d\.\d m from an end to the nearest pier$/);
    assert.match(row(rows, "Part 2"), /^3[12]\d\.\d m \(the river and 10 m onto each bank\) over 30\d\.\d m of river; spans up to 30\.\d m in the water, up to 40\.\d m from an end to the nearest pier$/);
    assert.equal(row(rows, "River width under the bridge"), undefined, "each part gives its own");
  });
  it("says a bank-to-pier span can be longer than the 30 m between piers in the water", () => {
    // 75 m of water: two piers 30 m apart, 22.5 m from each bank, so 32.5 m from each end of the deck to its nearest pier.
    const wide = [[[off(at, -2000, -37.5), off(at, 2000, -37.5), off(at, 2000, 37.5), off(at, -2000, 37.5), off(at, -2000, -37.5)]]];
    const s = bridgeSpan([off(at, 0, -20), off(at, 0, 20)], wide);
    const rows = cardRows({ ...base, properties: {}, bridge: { ...check, ...bridgeCard([s]) } });
    assert.match(row(rows, "Deck length"), /^9[45]\.\d m \(the river and 10 m onto each bank\)$/);
    assert.match(row(rows, "Spans"), /^up to 30\.0 m in the water; up to 32\.\d m from an end of the deck to the nearest pier, longer than in the water$/, JSON.stringify(rows));
    // A long deck over a narrow river: the piers stay in the water, so the end spans are long.
    const long = bridgeSpan([off(at, 0, -350), off(at, 0, 350)], river.slice(0, 1));
    assert.match(row(cardRows({ ...base, properties: {}, bridge: { ...check, ...bridgeCard([long]) } }), "Spans"), /^up to 28\.\d m in the water; up to 3[45]\d\.\d m from an end of the deck to the nearest pier, longer than in the water$/);
    // Under 30 m of water: no pier, one span end to end.
    const narrow = [[[off(at, -2000, -10), off(at, 2000, -10), off(at, 2000, 10), off(at, -2000, 10), off(at, -2000, -10)]]];
    const short = bridgeSpan([off(at, 0, -25), off(at, 0, 25)], narrow);
    assert.match(row(cardRows({ ...base, properties: {}, bridge: { ...check, ...bridgeCard([short]) } }), "Spans"), /^one span of 50\.\d m, end to end: no pier$/);
  });
});
