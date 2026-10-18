"""Checks and renders the TrueNAS app with TrueNAS' own validator and renderer.

Both come from github.com/truenas/apps_validation (installed by scripts/truenas.sh). The app
carries TrueNAS' template library in templates/library, as every app of their catalogue does.
Its `apps_render_app` command needs a TrueNAS-only package just to write the file atomically,
so this calls the same function and writes the file itself.

    truenas.py check APP_DIR                 questions.yaml valid, the library intact, every
                                             file of templates/test_values renders
    truenas.py render APP_DIR VALUES OUT     the compose file for your answers
"""

import os
import sys

import yaml
from apps_exceptions import ValidationErrors
from apps_validation.validate_questions import validate_questions_yaml
from apps_validation.validate_templates import validate_templates
from catalog_reader.app_utils import get_values
from catalog_templating.render import render_templates

SCHEMA = "dev.community.freeports-backend"


def check(app: str) -> None:
    validate_questions_yaml(os.path.join(app, "questions.yaml"), f"{SCHEMA}.questions")
    errors = ValidationErrors()
    validate_templates(app, f"{SCHEMA}.templates", errors)
    errors.check()
    print("truenas: questions.yaml valid, library intact, every test-values file renders")


def render(app: str, values: str, out: str) -> None:
    if not os.path.isfile(values):
        sys.exit(f"truenas: no values file {values!r}")
    # As apps_render_app does: the answers, then the app's static values on top.
    answers = get_values(values) | get_values(os.path.join(app, "ix_values.yaml"))
    compose = yaml.safe_load(render_templates(app, answers)["docker-compose.yaml"])
    if not compose or not compose.get("services"):
        sys.exit("truenas: the rendered compose file has no service")
    with open(out, "w") as f:
        yaml.safe_dump(compose, f, sort_keys=False)
    print(f"truenas: {out} — paste it into Apps > Discover Apps > Install via YAML")


def main() -> None:
    match sys.argv[1:]:
        case ["check", app]:
            check(app)
        case ["render", app, values, out]:
            render(app, values, out)
        case _:
            sys.exit(__doc__)


if __name__ == "__main__":
    main()
