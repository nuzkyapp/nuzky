import subprocess

from e2e.harness import CLI, FIXTURES


def agent_project(r):
    project = r.work / 'data/nuzky/projects/agent.nuzky'
    subprocess.run([str(CLI), 'new', str(project), str(FIXTURES / 'talk.mp4')], env=r.env, check=True, capture_output=True)
