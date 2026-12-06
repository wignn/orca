import { describe, expect, test } from "bun:test";
import {
  countryCodeToLanguage,
  decodeNewsEntities,
  formatArticleContent,
  languageDisplayName,
  matchesNewsSearch,
  resolveEffectiveTargetLanguage,
} from "../src/lib/news-reader";

describe("news-reader helpers", () => {
  test("decodes named, decimal, and hex HTML entities safely", () => {
    const sample =
      "USD/JPY&#8217;s rally &amp; &#8220;Fed&#8221; shift&nbsp;&mdash; EUR&#x20AC; holds";
    expect(decodeNewsEntities(sample)).toBe(
      "USD/JPY’s rally & “Fed” shift — EUR€ holds",
    );
    expect(decodeNewsEntities("Invalid &#99999999; entity")).toBe(
      "Invalid &#99999999; entity",
    );
  });

  test("formats real glued FXStreet & ActionForex scraped bodies into bullets and paragraphs", () => {
    const fxstreet =
      "USD/JPY slips 0.12% Friday but posts 0.69% weekly gain.Sustained move above 161.00 exposes 162.00, followed by 163.91.Break below 160.00 exposes 159.51, then 200-day SMA at 159.11.The USD/JPY drifts lower on Friday by 0.12%, even though markets still price in tightening.USD/JPY Price Forecast: Technical outlookThe US Dollar continued to fare well against the Japanese Yen while intervention fears remain elevated.";

    const parsed = formatArticleContent({
      title: "USD/JPY Price Forecast: Bulls eye 162.00",
      summary: "",
      content: fxstreet,
    });

    expect(parsed.hasFullBody).toBe(true);
    expect(parsed.bullets.length).toBeGreaterThanOrEqual(2);
    expect(parsed.bullets[0]).toContain("weekly gain.");
    expect(parsed.paragraphs.some((p) => p.includes("The US Dollar continued to fare well"))).toBe(
      true,
    );
    expect(parsed.conciseSummary.length).toBeGreaterThan(40);
    expect(parsed.tickers).toContain("USDJPY");
    expect(parsed.readMinutes).toBeGreaterThanOrEqual(1);
  });

  test("preserves camelCase brand names while separating glued headings", () => {
    const parsed = formatArticleContent({
      title: "Market wrap",
      summary: "",
      content:
        "Stocks rallied on TradingView and InvestingLive data feeds across major Asian indices today while bond yields steadied near multi-week lows.Macro outlookThe Federal Reserve signaled patience ahead of Friday payroll numbers.",
    });

    const combined = [...parsed.bullets, ...parsed.paragraphs].join("\n");
    expect(combined).toContain("TradingView");
    expect(combined).toContain("InvestingLive");
    expect(combined).toContain("lows.");
    expect(combined).toContain("The Federal Reserve");
  });

  test("generates extractive concise summary when backend summary is empty (ECB case)", () => {
    const parsed = formatArticleContent({
      title: "ECB Monetary Policy Decisions",
      summary: "",
      content:
        "The Governing Council decided today to keep the three key ECB interest rates unchanged at its meeting in Frankfurt.\n\n" +
        "Inflation continues to move closer to the medium-term target of two percent over the projected horizon, supported by moderating wage growth.\n\n" +
        "Asset purchase portfolios are declining at a measured and predictable pace as the Eurosystem no longer reinvests principal payments from maturing securities.",
    });

    expect(parsed.hasFullBody).toBe(true);
    expect(parsed.conciseSummary).toContain("Governing Council");
    expect(parsed.summaryPoints.length).toBeGreaterThanOrEqual(2);
  });

  test("matches multi-token search across title, summary, full body, source, and symbols", () => {
    const article = {
      title: "USD/JPY Weekly Outlook",
      summary: "Dollar yen consolidates near multi-decade highs.",
      content: "In the bigger picture, Bank of Japan intervention risk limits upside near 163.97.",
      source: "ActionForex",
      category: "Forex",
      symbols: ["USDJPY"],
    };

    expect(matchesNewsSearch(article, "intervention 163.97")).toBe(true);
    expect(matchesNewsSearch(article, "actionforex usdjpy")).toBe(true);
    expect(matchesNewsSearch(article, "bitcoin etf")).toBe(false);
    expect(matchesNewsSearch(article, "   ")).toBe(true);
  });

  test("maps IP country codes to localized target languages cleanly", () => {
    expect(countryCodeToLanguage("ID")).toBe("id");
    expect(countryCodeToLanguage("jp")).toBe("ja");
    expect(countryCodeToLanguage("TW")).toBe("zh-TW");
    expect(countryCodeToLanguage("US")).toBe("en");
    expect(countryCodeToLanguage("ZZ")).toBe("en");
    expect(languageDisplayName("id")).toBe("Bahasa Indonesia");

    expect(
      resolveEffectiveTargetLanguage({
        countryCode: "ID",
        countryName: "Indonesia",
        region: "Jakarta",
        city: "Jakarta",
        timezone: "Asia/Jakarta",
        languageCode: "id",
        languageName: "Bahasa Indonesia",
        source: "ip",
      }),
    ).toBe("id");
  });
});
