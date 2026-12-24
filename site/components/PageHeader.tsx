import { EditorMock, MOCK_H, MOCK_W, type EditorFocus } from "./EditorMock";
import { Fit } from "./Fit";
import { HeroDownload } from "./GetNuzky";
import { getRelease } from "@/lib/site";

export async function PageHeader({ heading, intro, focus }: { heading: [string, string]; intro: string; focus: EditorFocus }) {
  const release = await getRelease();
  return (
    <header className="flex flex-col items-center pt-16 text-center sm:pt-24">
      <h1 className="heading-xl">
        {heading[0]}
        <br />
        <span className="text-subtle">{heading[1]}</span>
      </h1>
      <p className="mt-7 max-w-[720px] text-[17px] text-muted sm:text-[20px]">{intro}</p>
      <div className="mt-10 w-full">
        <HeroDownload release={release} base="/" />
      </div>
      <Fit width={MOCK_W} height={MOCK_H} className="mt-10 sm:mt-12">
        <div className="relative size-full rounded-[14px] shadow-[0_50px_140px_rgb(0_0_0/0.9),0_0_0_1px_rgb(255_255_255/0.08)]">
          <EditorMock focus={focus} />
        </div>
      </Fit>
    </header>
  );
}
