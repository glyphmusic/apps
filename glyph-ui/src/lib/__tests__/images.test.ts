import { describe, expect, it } from "vitest";
import { highQualityUrl, imagePairFor, lowBannerUrl, lowQualityUrl } from "../images";

describe("dual-quality image URL helpers", () => {
  it("derives high and low Deezer cover/artist URLs", () => {
    const u = "https://e-cdns-images.dzcdn.net/images/cover/abc/500x500-000000-80-0-0.jpg";
    expect(highQualityUrl(u)).toBe("https://e-cdns-images.dzcdn.net/images/cover/abc/1000x1000-000000-80-0-0.jpg");
    expect(lowQualityUrl(u)).toBe("https://e-cdns-images.dzcdn.net/images/cover/abc/250x250-000000-80-0-0.jpg");
  });

  it("derives high and low Spotify album and artist URLs", () => {
    expect(highQualityUrl("https://i.scdn.co/image/ab67616d00001e02deadbeef")).toBe(
      "https://i.scdn.co/image/ab67616d0000b273deadbeef",
    );
    expect(lowQualityUrl("https://i.scdn.co/image/ab67616d0000b273deadbeef")).toBe(
      "https://i.scdn.co/image/ab67616d00001e02deadbeef",
    );
    expect(highQualityUrl("https://i.scdn.co/image/ab6761610000f178deadbeef")).toBe(
      "https://i.scdn.co/image/ab6761610000e5ebdeadbeef",
    );
    expect(lowQualityUrl("https://i.scdn.co/image/ab6761610000e5ebdeadbeef")).toBe(
      "https://i.scdn.co/image/ab6761610000f178deadbeef",
    );
  });

  it("handles Google/YouTube avatars and banners including fcrop64=", () => {
    expect(highQualityUrl("https://yt3.ggpht.com/abc=s176-c-k-c0x00ffffff-no-rj")).toBe(
      "https://yt3.ggpht.com/abc=s900-c-k-c0x00ffffff-no-rj",
    );
    expect(lowQualityUrl("https://yt3.ggpht.com/abc=s900-c-k-c0x00ffffff-no-rj")).toBe(
      "https://yt3.ggpht.com/abc=s176-c-k-c0x00ffffff-no-rj",
    );
    expect(highQualityUrl("https://yt3.ggpht.com/ban=w1060-fcrop64=1,0000-no-rj")).toBe(
      "https://yt3.ggpht.com/ban=w2560-fcrop64=1,0000-no-rj",
    );
    expect(lowBannerUrl("https://yt3.ggpht.com/ban=w2560-fcrop64=1,0000-no-rj")).toBe(
      "https://yt3.ggpht.com/ban=w480-fcrop64=1,0000-no-rj",
    );
  });

  it("handles SoundCloud, Audius, iTunes, and /v1/upstream wrappers", () => {
    expect(highQualityUrl("https://i1.sndcdn.com/art-large.jpg")).toBe("https://i1.sndcdn.com/art-t500x500.jpg");
    expect(lowQualityUrl("https://i1.sndcdn.com/art-t500x500.jpg")).toBe("https://i1.sndcdn.com/art-t200x200.jpg");
    expect(highQualityUrl("https://node.audius.co/c/480x480.jpg")).toBe("https://node.audius.co/c/1000x1000.jpg");
    expect(lowQualityUrl("https://node.audius.co/c/1000x1000.jpg")).toBe("https://node.audius.co/c/150x150.jpg");
    expect(highQualityUrl("https://is1-ssl.mzstatic.com/image/thumb/x/100x100bb.jpg")).toBe(
      "https://is1-ssl.mzstatic.com/image/thumb/x/1000x1000bb.jpg",
    );
    const proxied = "https://glyph.my/v1/upstream?url=https%3A%2F%2Fe-cdns-images.dzcdn.net%2Fimages%2Fcover%2Fx%2F500x500.jpg";
    expect(highQualityUrl(proxied)).toContain("1000x1000");
    expect(lowQualityUrl(proxied)).toContain("250x250");
  });

  it("omits high quality under Data Saver", () => {
    const u = "https://e-cdns-images.dzcdn.net/images/cover/abc/500x500.jpg";
    expect(imagePairFor(u, null, false)).toEqual({
      low: "https://e-cdns-images.dzcdn.net/images/cover/abc/250x250.jpg",
      high: "https://e-cdns-images.dzcdn.net/images/cover/abc/1000x1000.jpg",
    });
    expect(imagePairFor(u, null, true)).toEqual({
      low: "https://e-cdns-images.dzcdn.net/images/cover/abc/250x250.jpg",
      high: null,
    });
  });
});
