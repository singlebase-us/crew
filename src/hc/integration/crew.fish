# crew shell integration for fish (crew-rs PLAN §4.26 V4), loaded with fish --init-command.
# fish has already read config.fish by now. Report the working directory before each prompt
# as OSC 633 ; P ; Cwd (escaping as in VS Code's shellIntegration.fish). Nothing else.
status is-interactive; or exit

# \ -> \\, ; -> \x3b, bytes below 0x20 -> \xHH.
function __crew_escape
    set -l s (string replace --all -- '\\' '\\\\' $argv[1])
    set s (string replace --all -- ';' '\\x3b' $s)
    if string match --quiet --regex -- '[\x01-\x1f]' $s
        set -l out
        for c in (string split -- '' $s)
            if string match --quiet --regex -- '^[\x01-\x1f]$' $c
                set c (printf '\\x%02x' "'$c")
            end
            set out "$out$c"
        end
        set s $out
    end
    printf '%s' $s
end

function __crew_cwd --on-event fish_prompt
    printf '\e]633;P;Cwd=%s\a' (__crew_escape $PWD)
end
