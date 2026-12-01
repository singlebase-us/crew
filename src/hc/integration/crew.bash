# crew shell integration for bash (crew-rs PLAN §4.26 V4), loaded with bash --init-file.
# It loads the usual startup files, then reports the working directory before each prompt
# as OSC 633 ; P ; Cwd (escaping as in VS Code's shellIntegration-bash.sh). Nothing else.
if [ -n "${CREWSH_INTEGRATION-}" ]; then
	return 0
fi
CREWSH_INTEGRATION=1

# --init-file replaces the files an interactive non-login bash reads; read them as bash would.
if [ -r /etc/bash.bashrc ]; then
	. /etc/bash.bashrc
fi
if [ -r ~/.bashrc ]; then
	. ~/.bashrc
fi

# \ -> \\, ; -> \x3b, bytes below 0x20 -> \xHH. The result is in __crew_escaped.
__crew_escape() {
	local s="${1//\\/\\\\}"
	s="${s//;/\\x3b}"
	if [[ $s == *[$'\001'-$'\037']* ]]; then
		local out='' c i
		for ((i = 0; i < ${#s}; i++)); do
			c="${s:i:1}"
			if [[ $c == [$'\001'-$'\037'] ]]; then
				printf -v c '\\x%02x' "'$c"
			fi
			out+="$c"
		done
		s="$out"
	fi
	__crew_escaped="$s"
}

__crew_cwd() {
	local status=$?
	__crew_escape "$PWD"
	builtin printf '\e]633;P;Cwd=%s\a' "$__crew_escaped"
	return $status
}

# Run first, keeping the exit status for the user's own prompt commands.
if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
	PROMPT_COMMAND=(__crew_cwd "${PROMPT_COMMAND[@]}")
else
	PROMPT_COMMAND="__crew_cwd${PROMPT_COMMAND:+; $PROMPT_COMMAND}"
fi
