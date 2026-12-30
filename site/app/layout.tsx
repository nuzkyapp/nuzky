import type { Metadata, Viewport } from "next";
import { Anton, Geist_Mono, Inter, JetBrains_Mono } from "next/font/google";
import localFont from "next/font/local";
import { Analytics } from "@vercel/analytics/next";
import { description, url } from "@/lib/site";
import "./globals.css";

// The latin subset has every letter on the page except Č, š, ů and ž, which Inter keeps in an 85 KB file of its own,
// so they come from a 10 KB cut of that file. The mono face only sets the EDIT.md card far down the page, so it loads
// when that card needs it instead of competing with the hero for the first bytes.
const inter = Inter({ subsets: ["latin"], variable: "--font-inter", display: "swap" });
const interCzech = localFont({
  src: "../fonts/inter/czech-letters.woff2",
  weight: "100 900",
  variable: "--font-inter-czech",
  display: "swap",
  preload: false,
  adjustFontFallback: false,
  declarations: [{ prop: "unicode-range", value: "U+010C, U+0161, U+016F, U+017E" }],
});
const mono = JetBrains_Mono({ subsets: ["latin"], variable: "--font-mono-face", display: "swap", preload: false });
// The times in the editor mock, in the face the app sets them in.
const timecode = Geist_Mono({ subsets: ["latin"], variable: "--font-timecode-face", display: "swap", preload: false });
// The cover's hook in the editor mock, in the face the app's Outlined text uses.
const anton = Anton({ subsets: ["latin"], weight: "400", variable: "--font-anton-face", display: "swap", preload: false });

// Search results show the title, which names what people search for. Shares show the slogan.
const slogan = "Recording is the fun part. Nuzky does the boring one.";

export const metadata: Metadata = {
  metadataBase: new URL(url),
  title: { default: "Nuzky | Free, open source video editor for Mac, Windows and Linux", template: "%s | Nuzky" },
  description,
  applicationName: "Nuzky",
  openGraph: { title: slogan, description, url, siteName: "Nuzky", type: "website", locale: "en_US" },
  twitter: { card: "summary_large_image", title: slogan, description },
  robots: { index: true, follow: true, googleBot: { "max-image-preview": "large", "max-snippet": -1, "max-video-preview": -1 } },
};

export const viewport: Viewport = { themeColor: "#08080a", colorScheme: "dark" };

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    // The download block's script names the visitor's system on <html> before React hydrates (components/GetNuzky.tsx).
    <html lang="en" className={`${inter.variable} ${interCzech.variable} ${mono.variable} ${timecode.variable} ${anton.variable}`} suppressHydrationWarning>
      <body className="min-h-dvh overflow-x-hidden bg-site">
        {children}
        {/* Vercel Web Analytics counts visits without cookies or stored identifiers. */}
        <Analytics />
      </body>
    </html>
  );
}
