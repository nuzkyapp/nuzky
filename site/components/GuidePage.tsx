import type { Metadata } from "next";
import Link from "next/link";
import { Check } from "lucide-react";
import { FaqList } from "./Faq";
import { Footer } from "./Footer";
import { JsonLd, breadcrumbs, faqPage } from "./JsonLd";
import { Nav } from "./Nav";
import { PageHeader } from "./PageHeader";
import { SectionHeading } from "./SectionHeading";
import { comparisons } from "@/lib/comparisons";
import { guide, guides } from "@/lib/guides";
import { shareMetadata } from "@/lib/share";
import { url } from "@/lib/site";

export function guideMetadata(path: string): Metadata {
  const g = guide(path);
  return {
    title: { absolute: `${g.title} | Nuzky` },
    description: g.description,
    alternates: { canonical: path, types: { "text/markdown": `${path}.md` } },
    ...shareMetadata(path, g.title, g.description),
  };
}

const structuredData = (path: string) => {
  const g = guide(path);
  return {
    "@context": "https://schema.org",
    "@graph": [
      {
        "@type": "WebPage",
        "@id": url + path,
        url: url + path,
        name: g.title,
        description: g.description,
        inLanguage: "en",
        isPartOf: { "@id": `${url}/#website` },
        about: { "@id": `${url}/#app` },
      },
      breadcrumbs(path, g.name),
      faqPage(g.faq),
    ],
  };
};

export function GuidePage({ path }: { path: string }) {
  const g = guide(path);
  const others = [...guides.filter((o) => o.path !== path), ...comparisons];
  return (
    <>
      <JsonLd data={structuredData(path)} />
      <Nav base="/" />
      <main>
        <div className="mx-auto w-full max-w-[1240px] px-5">
          <PageHeader heading={g.heading} intro={g.intro} focus={g.focus} />

          <section className="pt-28 sm:pt-[150px]">
            <SectionHeading center first={g.stepsHeading[0]} second={g.stepsHeading[1]} />
            <ol className="mx-auto mt-12 max-w-[1000px] border-b border-white/[0.07]">
              {g.steps.map(({ title, text }) => (
                <li key={title} className="grid gap-x-6 gap-y-1.5 border-t border-white/[0.07] py-6 md:grid-cols-[300px_1fr]">
                  <h3 className="text-[18px] font-semibold tracking-[-0.01em]">{title}</h3>
                  <p className="text-[15px] leading-[1.5] text-muted md:pt-[2px]">{text}</p>
                </li>
              ))}
            </ol>
            <div className="surface mx-auto mt-12 max-w-[1000px] rounded-3xl p-7 sm:p-9">
              <h3 className="text-[22px] font-semibold tracking-[-0.02em]">Good to know</h3>
              <ul className="mt-5 grid gap-x-8 gap-y-3.5 md:grid-cols-2">
                {g.details.map((item) => (
                  <li key={item} className="flex gap-3 text-[15px] leading-[1.45]">
                    <Check className="mt-[3px] size-4 shrink-0 text-ok" />
                    {item}
                  </li>
                ))}
              </ul>
            </div>
          </section>

          <section className="pb-16 pt-28 sm:pt-[150px]">
            <SectionHeading center first="Questions." second="Short answers." />
            <FaqList items={g.faq} className="mt-12" />
            <nav aria-label="More about Nuzky" className="mx-auto mt-16 flex max-w-[820px] flex-wrap justify-center gap-x-7 gap-y-2">
              {others.map((o) => (
                <Link key={o.path} href={o.path} className="text-[14px] text-muted underline decoration-white/20 underline-offset-4 transition-colors hover:text-fg">
                  {o.name}
                </Link>
              ))}
            </nav>
          </section>
        </div>
      </main>
      <Footer />
    </>
  );
}
