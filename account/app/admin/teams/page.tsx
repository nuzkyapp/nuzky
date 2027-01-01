import type { ReactNode } from "react";
import { Field, Note, Panel, SecondaryButton, TextLink } from "@/components/ui";
import { adminServer } from "@/lib/team-web";
import { isAccountBlocked, listBlocked, listMembers, openReports } from "@/lib/teams";

type Action = "block-team" | "unblock-team" | "block-account" | "unblock-account" | "close-report";

function Do({ action, target, danger, children }: { action: Action; target: string; danger?: boolean; children: ReactNode }) {
  return (
    <form method="post" action="/api/admin/teams">
      <input type="hidden" name="action" value={action} />
      <input type="hidden" name="target" value={target} />
      <SecondaryButton type="submit" danger={danger}>
        {children}
      </SecondaryButton>
    </form>
  );
}

function Row({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3 not-first:border-t not-first:border-white/6 not-first:pt-3">
      <span className="min-w-0 text-[13px] wrap-anywhere">{title}</span>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

export default async function AdminTeamsPage() {
  const { database } = (await adminServer()).teams;
  const reports = openReports(database);
  const blocked = listBlocked(database);
  return (
    <main className="flex min-h-dvh justify-center px-5 pt-10 pb-16">
      <div className="flex w-full max-w-[720px] flex-col gap-3">
        <header className="mb-1 flex items-center justify-between gap-3">
          <h1 className="text-xl font-semibold">Teams and reports</h1>
          <span className="text-xs">
            <TextLink href="/admin">Telemetry</TextLink>
          </span>
        </header>

        {reports.length ? null : (
          <Panel title="Reports">
            <Note>Nothing is reported.</Note>
          </Panel>
        )}
        {reports.map((report) => (
          <Panel key={report.id} title={`${report.teamName}${report.teamState === "active" ? "" : ` (${report.teamState})`}`}>
            <p className="text-[13px] wrap-anywhere whitespace-pre-wrap">{report.reason}</p>
            <Note>
              {report.at.slice(0, 16).replace("T", " ")} · from {report.reporter ?? "a deleted account"} · team {report.teamId}
            </Note>
            {report.item ? (
              <pre className="max-h-60 overflow-auto rounded-lg bg-black/30 p-2.5 text-xs leading-[18px] wrap-anywhere whitespace-pre-wrap">
                {JSON.stringify(JSON.parse(report.item), null, 2)}
              </pre>
            ) : null}
            {report.teamState === "deleted"
              ? null
              : listMembers(database, "", report.teamId).map(({ id, name, email, role }) => (
                  <Row key={id} title={`${name}, ${email}${role === "admin" ? ", admin" : ""}`}>
                    {isAccountBlocked(database, email) ? (
                      <Do action="unblock-account" target={email}>
                        Unblock account
                      </Do>
                    ) : (
                      <Do action="block-account" target={email} danger>
                        Block account
                      </Do>
                    )}
                  </Row>
                ))}
            <div className="flex flex-wrap gap-3">
              {report.teamState === "active" ? (
                <Do action="block-team" target={report.teamId} danger>
                  Block team
                </Do>
              ) : null}
              <Do action="close-report" target={report.id}>
                Close report
              </Do>
            </div>
          </Panel>
        ))}

        <Panel title="Block an account">
          <Note>A blocked address can&apos;t open the teams it is in, and can&apos;t found or join one. Signing in and syncing go on.</Note>
          <form method="post" action="/api/admin/teams" className="flex flex-col gap-3">
            <input type="hidden" name="action" value="block-account" />
            <Field label="Email" type="email" name="target" required />
            <SecondaryButton type="submit" danger>
              Block account
            </SecondaryButton>
          </form>
        </Panel>

        {blocked.teams.length || blocked.accounts.length ? (
          <Panel title="Blocked">
            {blocked.teams.map(({ id, name }) => (
              <Row key={id} title={`Team ${name}`}>
                <Do action="unblock-team" target={id}>
                  Unblock team
                </Do>
              </Row>
            ))}
            {blocked.accounts.map((email) => (
              <Row key={email} title={email}>
                <Do action="unblock-account" target={email}>
                  Unblock account
                </Do>
              </Row>
            ))}
          </Panel>
        ) : null}
      </div>
    </main>
  );
}
