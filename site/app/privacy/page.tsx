import type { Metadata } from "next";
import { Footer } from "@/components/Footer";
import { Nav } from "@/components/Nav";

const contact = "tomades1@gmail.com";
const description = "What Nuzky, the optional Nuzky account and this website keep about you, where it is stored and how to delete it.";

export const metadata: Metadata = {
  title: "Privacy policy",
  description,
  alternates: { canonical: "/privacy" },
};

const sections: { heading: string; body: React.ReactNode[] }[] = [
  {
    heading: "Nuzky on your computer",
    body: [
      "Nuzky edits your videos on your computer, and your videos and projects stay there. Only when you also sign in to your Nuzky account on your phone do they go between the two, straight over your own network. We never receive them; what you share with a team is described under Teams below. Nuzky sends nothing about how you use it unless you allow it under Help improve Nuzky below.",
      "When you use an AI agent such as ChatGPT, Codex, Claude Code, OpenCode or Antigravity CLI, its provider can receive your messages, attached pictures and file paths. The agent can also ask for the transcript, project details and frames of your video.",
      "Other features that need the internet talk straight to the service they use: GitHub for updates and plugins, GitHub or Hugging Face for model downloads, Openverse or Freesound when you search for sounds, OpenAI through your own Codex when you ask for a sound to be made, ElevenLabs on your own API key for the sounds you describe, the text its voices read, the speech of a video you have dubbed and, if you choose ElevenLabs to transcribe, the sound of your recordings, which carry the voices in them, YouTube when you paste a link, and the address of a picture an AI agent asks Nuzky to download. Edit in the phone's browser shares the preview, timeline, AI chat and requested exports with devices you connect on your own network. A plugin you allow full access can read your files and use the internet like any program you run. These services follow their own privacy policies. We don't see that traffic.",
    ],
  },
  {
    heading: "Nuzky on your phone",
    body: [
      "The phone app edits, transcribes and exports on the phone, unless you choose your ElevenLabs account to transcribe. Your videos and projects stay on it, or go straight to your own computer when both are signed in to your Nuzky account, and the app sends us nothing about how you use it unless you allow it under Help improve Nuzky below. It works without an account; if you sign in to one, the section about the Nuzky account below applies to the phone too. With your permission it shows your photo library so you can pick from it, and copies only what you pick into the app; you can also give it only some of your photos in the phone's settings. It listens to the microphone only while you have Voiceover open or film yourself in the intro, and we never receive the recording. It uses the camera to film you there and to scan the sign-in code your computer shows, and keeps no picture of the code. On Android the code is read by Google's ML Kit, which reads it on the phone and sends Google technical data about the phone, the app and how well the reading went, with an identifier of the installation, never the picture. On an iPhone it asks to use your local network, to reach your computer there. It saves exports to Photos or the Gallery unless you turn that off.",
      "AI editing runs on the service you choose: Claude with your own Anthropic API key, a model on OpenRouter with your own OpenRouter API key, or ChatGPT on your plan. The phone sends what you write, the pictures you attach, your editing style, the transcript and the frames the AI checks straight to Anthropic, OpenRouter or OpenAI, which follow their own privacy policies. OpenRouter also gets a random number for the chat and passes all but your key on to a company that runs the model you choose, and when the AI searches the web there, the words it searches for can go to a search service OpenRouter uses, such as Exa. When you or the AI have a sound made, OpenRouter gets only its description and passes it to the company whose AI makes it, ByteDance for effects or Google for music. After an update that changes how your editing style is written, Nuzky sends your own rules to the AI you already edit with once, to rewrite them; you can put the earlier version back. Your API keys, your ChatGPT sign-in and the sign-in to your Nuzky account stay on the phone: in the Keychain on an iPhone, and encrypted under a key of the Android Keystore on Android.",
      "Other features that need the internet talk straight to the service they use: GitHub or Hugging Face for model downloads, Openverse, or Freesound when you add your own key, for the words you search sounds with and the site a sound comes from when you play or add it, ElevenLabs, when you add your own key, for the sounds you describe, the text its voices read, the speech of a video you have dubbed and, if you choose ElevenLabs to transcribe, the sound of your recordings, which carry the voices in them, and the address of a picture the AI asks Nuzky to download. We don't see that traffic. A font you add is copied into the app.",
      "If you back your phone up to iCloud or Google, the backup includes your Nuzky projects, transcripts and editing style, on an iPhone also the voiceovers you recorded. The videos, photos and models Nuzky keeps are left out of it.",
    ],
  },
  {
    heading: "Help improve Nuzky",
    body: [
      "Nuzky, on the computer and on the phone, asks once whether it may send us two things, and both stay off unless you turn them on. You can change either at any time in Settings › Privacy.",
      "Problems and usage: crashes and errors with the last steps before them, how long jobs such as exports take and how they end, the format of the files a failed job used (container, codecs, size, frame rate, rotation, the make and model of the camera or phone that recorded them and the software that wrote them, such as DaVinci Resolve), which agent and model you use in the AI panel, which of its tools fail and why an agent could not start, how often each feature is used, and your Nuzky version, system, graphics card and memory, on the phone also its model. Nuzky removes text you typed, folders and the names of your project and files before it sends anything. It never sends your videos, sound, frames, captions or transcripts.",
      "AI conversations, only if you tick it separately: what you write in the AI panel, what the agent answers, the tools it calls with their inputs, each text in an input cut to 300 characters, and why an answer failed. Inputs can hold words from your transcript, the text of captions and thumbnails and web addresses. Nuzky leaves out tool results. The conversation can still include quotes from your video. Leave this off if your messages or the replies are private.",
      "If Nuzky closes unexpectedly, you can send us its bug report with one click, even with both off. It holds the same kind of information as Problems and usage and the end of Nuzky's log, with the same things removed.",
      "On the phone you can also report an answer of the AI. The report holds the part of the answer you leave in it, exactly as you see it before you send it, what you say is wrong with it, the AI's model, your Nuzky version and the phone's model and system.",
      "Nuzky sends this to account.nuzky.app with a random number of your installation, never your account or email. The server briefly holds your IP address in memory to limit requests. It leaves the address out of telemetry records and logs. It keeps reports for 90 days, excludes them from backups and deletes them when you choose Delete what was sent in Settings › Privacy. We use it only to fix Nuzky and decide what to improve, based on your consent, which you can withdraw at any time.",
    ],
  },
  {
    heading: "The optional Nuzky account",
    body: [
      "You don't need an account to use Nuzky. If you create one, the account server at account.nuzky.app keeps your email address and, if you sign in with Apple or Google, your name. On the computer and on the phone you sign in with Apple, with Google or with a code we email you. Apple tells us your name once and your email address, or one that hides it if you choose so. Google tells us your name, email address and profile picture, of which we keep the web address. The app, on the computer and on the phone, downloads the picture from Google to show it beside your account and deletes it when you sign out. We keep the sign-in tokens of both encrypted. You don't need a password; if you set one, the account keeps a one-way hash of it, never the password itself. A computer that is signed in can also sign your phone in with a code you scan. The code works once and for five minutes, and the server deletes it, with the names of the two devices, about two hours later at the latest. For each signed-in browser, computer or phone it keeps the IP address and the browser's user agent until you sign out there or delete the account.",
      "While Nuzky is signed in, the account also keeps your style (your EDIT.md and which of its rules Nuzky may change) and your own caption styles, so they are the same on every computer and phone you sign in on. You can restore earlier versions for up to 90 days. The account keeps up to 500 versions of each, always including the current one, with the name of the computer or the model of the phone and what changed. Your EDIT.md can include recording names and quotes from transcripts. The videos, projects, transcript files and local learning history never reach the account server, also when you are in a team.",
      "So that your computer and phone find each other, the account keeps the devices signed in to it: the name of each, whether it is a computer or a phone, a computer's addresses in your own network, the fingerprint of the public key the device proves itself with and when it was last seen. A device goes from the list when you sign out on it, 60 days after it was last used or when you delete the account. Your projects and videos then go straight between your own devices over your own network, encrypted, and never through our server.",
      "When you choose a password, the server sends the first five characters of its SHA-1 hash to Have I Been Pwned to check whether it appeared in a data leak. The password itself never leaves the server.",
      "The server sends you sign-in and password codes by email through Resend. Its logs record the IP address, time and page of each request, without codes, tokens or cookies. To stop password guessing it also counts recent requests per IP address and page, even before you sign in. We use these only to find faults and stop abuse.",
      "The server and its backups run on Oracle Cloud in Frankfurt, Germany. We use your data only to sign you in and to keep your account working. We don't sell it, share it for advertising or use it to train AI.",
    ],
  },
  {
    heading: "Teams",
    body: [
      "With a Nuzky account you can make a team or accept an invitation to one. A team shares a library: the logos, pictures, music, sounds, caption styles, style rules, templates, fonts and filters its people put in it. Nothing gets there by itself. Nuzky shows what will be shared before you add your own rules, and leaves out the names of your recordings and the quotes from them. Videos and projects are never shared, also when they are part of a template. A song from YouTube is shared as a link only.",
      "Everyone in the team can see, use and change what is in the library, and their Nuzky downloads it to their computers and phones. They also see your name, or the part of your email address before the @ when your account has no name, your email address and what you added or changed and when. Somebody who leaves or is removed keeps what they already used in their own videos.",
      "The account server keeps the library with earlier versions for up to 90 days. The files are stored by Cloudflare in its R2 storage in the European Union and pass through our server, which checks on each download that the person is in the team. What you move to the trash is deleted for good after 30 days, or at once when an admin empties it.",
      "To invite somebody, an admin gives us their email address. We use it only to send the invitation and to check who accepts it, and delete it when the invitation is accepted or withdrawn, or soon after it runs out in 7 days. When somebody reports a team or something in it, we keep the report with the account it came from, and we may look at what was reported and block a team or an account. A blocked account's email address is kept so that the block holds.",
      "When you leave a team or delete your account, what you added stays with the team under your name; delete it first if it should not. An admin who deletes the team deletes its library and files for everyone. If you are the only admin of a team with other people, hand it over or delete it before you delete your account.",
    ],
  },
  {
    heading: "This website",
    body: [
      "nuzky.app runs on Vercel. Vercel Web Analytics records the page, the page you came from, your approximate location (country, region and city) and your browser, operating system and device type, without cookies. It tells visitors apart by a hash that it discards after a day, so a visit can't be tied to you.",
    ],
  },
  {
    heading: "Deleting your data",
    body: [
      <>
        In the phone app, open Settings › Nuzky account and choose Delete account. Anywhere else, sign in at{" "}
        <a href="https://account.nuzky.app/account" className="text-fg underline decoration-white/30 underline-offset-4">
          account.nuzky.app/account
        </a>{" "}
        and choose Delete account. Your email address, name, password, sign-ins, devices, synced style and caption styles and their earlier versions are
        deleted at once, and every computer and phone is signed out. If you signed in with Apple, we also tell Apple to end that sign-in. Copies in the backups expire on their own. What is on your computer and phone stays there. You can
        also ask us by email to delete your account or to send you what it holds.
      </>,
      "What you shared under Help improve Nuzky, and the reports you sent, are deleted with Delete what was sent in Settings › Privacy, and by themselves after 90 days. Your account has no part in them, so deleting it does not delete them.",
    ],
  },
  {
    heading: "Your rights and contact",
    body: [
      <>
        Nuzky is run by Tomáš Mach. Write to{" "}
        <a href={`mailto:${contact}`} className="text-fg underline decoration-white/30 underline-offset-4">
          {contact}
        </a>{" "}
        to see, correct or delete what we keep about you, or with any question about this policy. If you think we handle your data wrongly, you can also
        complain to the Czech Office for Personal Data Protection (ÚOOÚ).
      </>,
      "When this policy changes, we update it here and change the date below.",
    ],
  },
];

export default function Page() {
  return (
    <>
      <Nav base="/" />
      <main className="mx-auto w-full max-w-[760px] px-5 pb-24 pt-16 sm:pt-24">
        <h1 className="heading-lg">Privacy policy</h1>
        <p className="mt-5 text-[17px] leading-[1.55] text-muted">{description}</p>
        {sections.map(({ heading, body }) => (
          <section key={heading} id={heading.toLowerCase().replaceAll(" ", "-")} className="mt-12 scroll-mt-24">
            <h2 className="text-[22px] font-semibold tracking-[-0.02em]">{heading}</h2>
            {body.map((paragraph, i) => (
              <p key={i} className="mt-4 text-[16px] leading-[1.6] text-muted">
                {paragraph}
              </p>
            ))}
          </section>
        ))}
        <p className="mt-12 text-[14px] text-subtle">Last updated 1 January 2027.</p>
      </main>
      <Footer />
    </>
  );
}
