 git ls-files -- . \
    ':(exclude)vendor' \
    ':(exclude)node_modules' \
    ':(exclude)dist' \
    ':(exclude)video'   \
    ':(exclude)*.png' \
    ':(exclude)*.svg' \
    ':(exclude)*.mp3' \
    ':(exclude)*.mp4' \
    ':(exclude)*.yaml' \
    ':(exclude)*.json' \
    ':(exclude)*.md' \
    ':(exclude)*pnpm.lock' \
    ':(exclude)*yarn.lock' \
    ':(exclude)*package-lock.json' \
    ':(exclude)src/migration' \
    ':(exclude)plugin/python' \
    ':(exclude)Cargo.lock' \
    ':(exclude)Cargo.toml' \
    ':(exclude).*' \
    ':(exclude)*.md' \
    ':(exclude)src/sop/builtin' \
    ':(exclude)scripts' \
    | xargs wc -l | sort -n
