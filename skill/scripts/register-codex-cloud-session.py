#!/usr/bin/env python3
"""Register the current Codex Cloud chat without opening its transcript."""

import json
import os
import re
import sys
from urllib.error import HTTPError, URLError
from urllib.request import HTTPRedirectHandler, Request, build_opener


PATH = "/collect/v1/codex-cloud-registration"
UUID = re.compile(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}")
BEARER = re.compile(r"[A-Za-z0-9._~+/\-]+=*")
DNS_LABEL = r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?"
HOST = rf"(?:{DNS_LABEL}\.)+[a-z](?:[a-z0-9-]{{0,61}}[a-z0-9])?"
ENDPOINT = re.compile(rf"https://{HOST}(?::443)?{re.escape(PATH)}")


class NoRedirects(HTTPRedirectHandler):
    def redirect_request(self, request, response, code, message, headers, url):
        return None


def registration_request(environment):
    thread_id = environment.get("CODEX_THREAD_ID", "")
    if not UUID.fullmatch(thread_id) or thread_id == "00000000-0000-0000-0000-000000000000":
        raise ValueError("Codex Cloud did not supply a canonical chat ID.")

    url = environment.get("TIMNEH_CODEX_REGISTRATION_URL", "")
    if len(url) > 512 or not ENDPOINT.fullmatch(url):
        raise ValueError("Set TIMNEH_CODEX_REGISTRATION_URL to the dedicated HTTPS endpoint.")

    placeholder = environment.get("TIMNEH_CODEX_REGISTRATION_AUTH", "")
    if not 1 <= len(placeholder) <= 512 or not BEARER.fullmatch(placeholder):
        raise ValueError("The Codex Cloud registration HTTP secret is missing or invalid.")

    return Request(
        url,
        data=json.dumps({"thread_id": thread_id}, separators=(",", ":")).encode("ascii"),
        headers={"Authorization": f"Bearer {placeholder}", "Content-Type": "application/json"},
        method="POST",
    )


def main():
    if len(sys.argv) != 1:
        print("Run without arguments in the configured Codex Cloud environment.", file=sys.stderr)
        return 2
    try:
        request = registration_request(os.environ)
    except ValueError as error:
        print(error, file=sys.stderr)
        return 2

    try:
        with build_opener(NoRedirects()).open(request, timeout=10) as response:
            if response.status == 204:
                return 0
    except HTTPError as error:
        error.close()
    except (URLError, OSError, ValueError):
        pass
    print("The gateway did not confirm Codex Cloud registration.", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
