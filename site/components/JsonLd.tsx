import type { Faq } from "@/lib/content";
import { url } from "@/lib/site";

// Structured data for search engines. `<` is escaped so no string in the data can close the script tag.
export function JsonLd({ data }: { data: object }) {
  return <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(data).replace(/</g, "\\u003c") }} />;
}

export const breadcrumbs = (path: string, name: string) => ({
  "@type": "BreadcrumbList",
  itemListElement: [
    { "@type": "ListItem", position: 1, name: "Nuzky", item: url },
    { "@type": "ListItem", position: 2, name, item: url + path },
  ],
});

export const faqPage = (faq: Faq[]) => ({
  "@type": "FAQPage",
  mainEntity: faq.map(({ q, a }) => ({ "@type": "Question", name: q, acceptedAnswer: { "@type": "Answer", text: a } })),
});
