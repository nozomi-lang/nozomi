#!/usr/bin/env python3
"""Makes posts for `related_post_gen`, the same ones each time.

    python3 comparisons/related_posts/more_posts.py posts.json 60000

The generator of the contest needs two packages, and makes other posts each time. This does
what it does: an id of 8 characters, a sentence as the title, and 4 or 5 of the same 28 tags."""

import json, pathlib, random, string, sys

TAGS = """docker python javascript golang rust java kafka redis postgres mongodb mysql cassandra react vue
angular svelte flask django asp.net spring express flutter unreal godot wasm tutorial course game""".split()
WORDS = """among voice value from parent finish sound bag before kind someone human care book stuff finally
itself run language argue enter push situation mission recognize through morning miss guess cover sure""".split()


def write(path, count):
    pick = random.Random(count)

    def post():
        title = " ".join(pick.choices(WORDS, k=pick.randint(4, 8))).capitalize() + "."
        letters = "".join(pick.choices(string.ascii_lowercase + string.digits, k=8))
        return {"_id": letters, "title": title, "tags": sorted(pick.sample(TAGS, pick.randint(4, 5)))}

    path.write_text(json.dumps([post() for _ in range(count)]))


if __name__ == "__main__":
    write(pathlib.Path(sys.argv[1]), int(sys.argv[2]))
