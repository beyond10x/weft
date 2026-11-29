#!/bin/sh
# Check hook: the self-test of the npm ci skip of tools/docs-site.sh (tools/test-docs-site-install.sh):
# the install under target/website/ on a fixture tree with stubs of node and npm, both sides of each
# input of the digest, and the link website/node_modules ignored by git. No network, under a second.
exec "$(dirname "$0")/../test-docs-site-install.sh"
