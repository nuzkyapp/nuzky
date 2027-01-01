import type { Metadata } from "next";
import { Footer } from "@/components/Footer";
import { Nav } from "@/components/Nav";

const contact = "tomades1@gmail.com";
const description = "The rules for what you share with a team in Nuzky. Editing on your own computer or phone needs none of this.";

export const metadata: Metadata = {
  title: "Terms for teams",
  description,
  alternates: { canonical: "/terms" },
};

const mail = (
  <a href={`mailto:${contact}`} className="text-fg underline decoration-white/30 underline-offset-4">
    {contact}
  </a>
);

const sections: { heading: string; body: React.ReactNode[] }[] = [
  {
    heading: "What you share",
    body: [
      "Share only what you may share: your own logos, music, fonts, pictures and templates, or those whose licence lets your whole team use them. Buying a song or a font for yourself often does not cover other people. You answer for what you add.",
      "What you add stays yours. You let us store it and send it to the people in your team, and you let them use it in their videos. We use it for nothing else.",
    ],
  },
  {
    heading: "What doesn't belong there",
    body: [
      "Nothing that breaks the law or somebody else's rights, no sexual content involving children, no calls to violence or hatred, no harassment, no malware, and no use of a team as general file storage.",
    ],
  },
  {
    heading: "Reporting and removal",
    body: [
      <>Anyone in a team can report the team or something in it in Nuzky. Anybody else, such as the owner of a song, can write to {mail}: say what it is, where you saw it and why it should not be there.</>,
      "We look at every report and can remove what was reported, block the team or block the account that added it. If you think we were wrong, reply and we will look at it again.",
    ],
  },
  {
    heading: "The service",
    body: [
      "Teams are free, with 1 GB for each. Keep your own copies of anything important: we do our best to keep the library safe, but we can't promise that it is always available. If we ever have to end teams, we will say so ahead, so you can take your files with you.",
      "An admin decides who is in the team and can delete it. What a person added stays with the team when they leave.",
    ],
  },
  {
    heading: "Who runs it",
    body: [<>Nuzky is run by Tomáš Mach from the Czech Republic, whose law applies to these terms. Rights the law of your own country gives you as a consumer stay yours. Questions go to {mail}.</>],
  },
];

export default function Page() {
  return (
    <>
      <Nav base="/" />
      <main className="mx-auto w-full max-w-[760px] px-5 pb-24 pt-16 sm:pt-24">
        <h1 className="heading-lg">Terms for teams</h1>
        <p className="mt-5 text-[17px] leading-[1.55] text-muted">{description}</p>
        {sections.map(({ heading, body }) => (
          <section key={heading} className="mt-12">
            <h2 className="text-[22px] font-semibold tracking-[-0.02em]">{heading}</h2>
            {body.map((paragraph, i) => (
              <p key={i} className="mt-4 text-[16px] leading-[1.6] text-muted">
                {paragraph}
              </p>
            ))}
          </section>
        ))}
        <p className="mt-12 text-[14px] text-subtle">Last updated 31 December 2026.</p>
      </main>
      <Footer />
    </>
  );
}
