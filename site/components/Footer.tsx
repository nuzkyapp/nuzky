import Image from "next/image";
import { comparisons } from "@/lib/comparisons";
import { guides } from "@/lib/guides";
import { buildFromSource, license, releases, repo } from "@/lib/site";

export function Footer() {
  const links = [
    ...comparisons.map((c) => [c.name, c.path] as const),
    ...guides.map((g) => [g.name, g.path] as const),
    ["GitHub", repo],
    ["Releases", releases],
    ["Building from source", buildFromSource],
    ["License", license],
    ["Privacy", "/privacy"],
    ["Terms for teams", "/terms"],
  ] as const;
  return (
    <footer className="mx-auto w-full max-w-[1240px] px-5">
      <div className="flex flex-col gap-5 border-t border-white/[0.07] pb-12 pt-8 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex shrink-0 items-center gap-2.5 text-[13px] text-muted">
          <Image src="/media/icon.png" alt="" width={24} height={24} />
          Nuzky · Open source under GPL-3.0
        </div>
        <nav aria-label="Project" className="flex flex-wrap gap-x-4.5 gap-y-2">
          {links.map(([label, href]) => (
            <a key={label} href={href} className="text-[13px] text-muted transition-colors hover:text-fg">
              {label}
            </a>
          ))}
        </nav>
      </div>
    </footer>
  );
}
