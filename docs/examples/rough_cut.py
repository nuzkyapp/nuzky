"""Cuts a talking video into a captioned reel through Nuzky's MCP server.

    uv run --with "mcp>=2,<3" rough_cut.py <nuzky program> <project.nuzky> <new-video.mp4>

The program is `nuzky-app` of the installed app or `nuzky` built from source. The project has the video on its main
track. The new video goes beside the project, or in your Videos folder when the project is in Nuzky's own,
unless its path is absolute.
"""

import asyncio
import sys

from mcp import Client, StdioServerParameters


class Refused(Exception):
    pass


class Nuzky:
    def __init__(self, client: Client):
        self.client = client

    async def call(self, tool: str, **arguments) -> dict:
        result = await self.client.call_tool(tool, arguments)
        if result.is_error:
            raise Refused(f"{tool}: {result.content[0].text}")
        return result.structured_content

    async def finish(self, job: dict) -> dict:
        while job["status"] == "running":
            job = await self.call("job", job_id=job["job_id"], action="wait")
        if job["status"] != "done":
            raise Refused(f"{job['kind']} {job['status']}: {job.get('error', '')}")
        return job["result"]


async def cut(nuzky: Nuzky) -> dict:
    retakes = await nuzky.call("analyze", kind="retakes")
    run_id = (await nuzky.call("begin_run", label="Rough cut"))["run_id"]
    try:
        result = await nuzky.call(
            "edit_transcript",
            run_id=run_id,
            transcript_key=retakes["transcript_key"],
            delete=retakes["suggested_delete"],
        )
        await nuzky.call("build_captions", run_id=run_id)
    except BaseException:
        await nuzky.call("end_run", run_id=run_id, action="discard")
        raise
    await nuzky.call("end_run", run_id=run_id, action="keep")
    return result["duration_us"]


async def edit(nuzky: Nuzky, video: str) -> None:
    print("Recognising speech")
    await nuzky.finish(await nuzky.call("transcribe"))
    print("Cutting retakes and pauses, adding captions")
    seconds = await cut(nuzky)
    print(f"{seconds['before'] / 1e6:.1f} s became {seconds['after'] / 1e6:.1f} s")
    print("Exporting")
    exported = await nuzky.finish(await nuzky.call("export_video", path=video, preset="reels"))
    print(f"Wrote {exported['path']}")


async def main(program: str, project: str, video: str) -> str | None:
    server = StdioServerParameters(command=program, args=["mcp", "--project", project, "--allow-write"])
    async with Client(server) as client:
        try:
            await edit(Nuzky(client), video)
        except Refused as refused:
            return str(refused)


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    sys.exit(asyncio.run(main(*sys.argv[1:])))
