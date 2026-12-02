import { describe, expect, it } from "vitest";
import { highQualityUrl, imagePairFor, lowBannerUrl, lowQualityUrl, mediumBannerUrl, mediumQualityUrl } from "../images";

describe("images quality helpers", () => {
  it("derives 3-tier Deezer low/medium/high URLs", () => {
    const u = "https://e-cdns-images.dzcdn.net/images/cover/abc/500x500-000000-80-0-0.jpg";
    expect(lowQualityUrl(u)).toBe("https://e-cdns-images.dzcdn.net/images/cover/abc/250x250-000000-80-0-0.jpg");
    expect(mediumQualityUrl(u)).toBe("https://e-cdns-images.dzcdn.net/images/cover/abc/500x500-000000-80-0-0.jpg");
    expect(highQualityUrl(u)).toBe("https://e-cdns-images.dzcdn.net/images/cover/abc/1000x1000-000000-80-0-0.jpg");
  });

  it("derives 3-tier Spotify album & artist URLs", () => {
    const album = "https://i.scdn.co/image/ab67616d00001e02deadbeef";
    expect(highQualityUrl(album)).toBe("https://i.scdn.co/image/ab67616d0000b273deadbeef");
    expect(mediumQualityUrl("https://i.scdn.co/image/ab67616d0000b273deadbeef")).toBe(album);
    expect(lowQualityUrl("https://i.scdn.co/image/ab67616d0000b273deadbeef")).toBe(album);

    const artist = "https://i.scdn.co/image/ab6761610000f178deadbeef";
    expect(lowQualityUrl("https://i.scdn.co/image/ab6761610000e5ebdeadbeef")).toBe(artist);
    expect(mediumQualityUrl("https://i.scdn.co/image/ab6761610000e5ebdeadbeef")).toBe("https://i.scdn.co/image/ab67616100005174deadbeef");
    expect(highQualityUrl(artist)).toBe("https://i.scdn.co/image/ab6761610000e5ebdeadbeef");
  });

  it("derives 3-tier Google/YouTube avatar, YTM cover, and banner URLs", () => {
    const av = "https://yt3.ggpht.com/abc=s176-c-k-c0x00ffffff-no-rj";
    expect(lowQualityUrl("https://yt3.ggpht.com/abc=s900-c-k-c0x00ffffff-no-rj")).toBe(av);
    expect(mediumQualityUrl("https://yt3.ggpht.com/abc=s900-c-k-c0x00ffffff-no-rj")).toBe("https://yt3.ggpht.com/abc=s480-c-k-c0x00ffffff-no-rj");
    expect(highQualityUrl(av)).toBe("https://yt3.ggpht.com/abc=s900-c-k-c0x00ffffff-no-rj");

    const ban = "https://yt3.ggpht.com/ban=w2560-fcrop64=1,0000-no-rj";
    expect(lowBannerUrl(ban)).toBe("https://yt3.ggpht.com/ban=w480-fcrop64=1,0000-no-rj");
    expect(mediumBannerUrl(ban)).toBe("https://yt3.ggpht.com/ban=w1060-fcrop64=1,0000-no-rj");
    expect(highQualityUrl(ban)).toBe("https://yt3.ggpht.com/ban=w2560-fcrop64=1,0000-no-rj");

    const ytm = "https://lh3.googleusercontent.com/xyz=w1000-h1000-l90-rj";
    expect(lowQualityUrl(ytm)).toBe("https://lh3.googleusercontent.com/xyz=w226-h226-l90-rj");
    expect(mediumQualityUrl(ytm)).toBe("https://lh3.googleusercontent.com/xyz=w544-h544-l90-rj");
    expect(highQualityUrl(ytm)).toBe(ytm);
  });

  it("rewrites SoundCloud, Audius, iTunes, CAA, and /v1/upstream wrappers across 3 tiers", () => {
    expect(lowQualityUrl("https://i1.sndcdn.com/a-t500x500.jpg")).toBe("https://i1.sndcdn.com/a-t200x200.jpg");
    expect(mediumQualityUrl("https://i1.sndcdn.com/a-t500x500.jpg")).toBe("https://i1.sndcdn.com/a-t300x300.jpg");
    expect(highQualityUrl("https://i1.sndcdn.com/a-large.jpg")).toBe("https://i1.sndcdn.com/a-t500x500.jpg");

    expect(lowQualityUrl("https://node.audius.co/c/1000x1000.jpg")).toBe("https://node.audius.co/c/150x150.jpg");
    expect(mediumQualityUrl("https://node.audius.co/c/1000x1000.jpg")).toBe("https://node.audius.co/c/480x480.jpg");
    expect(highQualityUrl("https://node.audius.co/c/150x150.jpg")).toBe("https://node.audius.co/c/1000x1000.jpg");

    expect(lowQualityUrl("https://is1-ssl.mzstatic.com/image/thumb/x/1000x1000bb.jpg")).toBe("https://is1-ssl.mzstatic.com/image/thumb/x/200x200bb.jpg");
    expect(mediumQualityUrl("https://is1-ssl.mzstatic.com/image/thumb/x/1000x1000bb.jpg")).toBe("https://is1-ssl.mzstatic.com/image/thumb/x/500x500bb.jpg");
    expect(highQualityUrl("https://is1-ssl.mzstatic.com/image/thumb/x/100x100bb.jpg")).toBe("https://is1-ssl.mzstatic.com/image/thumb/x/1000x1000bb.jpg");

    expect(lowQualityUrl("https://coverartarchive.org/release/1/front")).toBe("https://coverartarchive.org/release/1/front-250");
    expect(mediumQualityUrl("https://coverartarchive.org/release/1/front")).toBe("https://coverartarchive.org/release/1/front-500");
    expect(highQualityUrl("https://coverartarchive.org/release/1/front-250")).toBe("https://coverartarchive.org/release/1/front");

    const proxied = "https://glyph.my/v1/upstream?url=https%3A%2F%2Fe-cdns-images.dzcdn.net%2Fimages%2Fcover%2Fx%2F500x500-000000-80-0-0.jpg";
    expect(lowQualityUrl(proxied)).toContain("250x250");
    expect(mediumQualityUrl(proxied)).toContain("500x500");
    expect(highQualityUrl(proxied)).toContain("1000x1000");
  });

  it("imagePairFor enforces low-only under Data Saver and 3 tiers normally", () => {
    const u = "https://e-cdns-images.dzcdn.net/images/cover/abc/500x500.jpg";
    expect(imagePairFor(u, null, false)).toEqual({
      low: "https://e-cdns-images.dzcdn.net/images/cover/abc/250x250.jpg",
      medium: "https://e-cdns-images.dzcdn.net/images/cover/abc/500x500.jpg",
      high: "https://e-cdns-images.dzcdn.net/images/cover/abc/1000x1000.jpg",
    });
    expect(imagePairFor(u, null, true)).toEqual({
      low: "https://e-cdns-images.dzcdn.net/images/cover/abc/250x250.jpg",
      medium: null,
      high: null,
    });
  });
});
