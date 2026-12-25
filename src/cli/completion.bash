# Load in Bash with: source <(jafar-tunnel completion bash)
_jafar_tunnel_complete() {
    local cur=${COMP_WORDS[COMP_CWORD]-} prev=${COMP_WORDS[COMP_CWORD-1]-}
    local cmd=${COMP_WORDS[1]-} words='' item file name
    local commands='@COMMANDS@'
    local files=0 names=0 IFS=$' \t\n'
    COMPREPLY=()
    if (( COMP_CWORD == 1 )); then
        words=$commands
    elif (( COMP_CWORD == 2 )); then
        case "$cmd" in
            help) words="$commands --json" ;;
            --help) words='--json' ;;
            completion) words='bash' ;;
            suggest-port) words='tcp udp' ;;
            addresses) words='--public --json' ;;
            core-status|list) words='--json' ;;
            status|doctor) names=1; words='--json' ;;
            watch) names=1; words='--interval --count --json' ;;
            validate|inspect-link|verify-backup|backup-all|check-pair) files=1 ;;
            start|stop|restart|enable|disable|logs|backup|backups|restore|restore-archive|apply|export-link) names=1 ;;
        esac
        [[ $cur != -* ]] || words+=" --help"
    else
        case "$cmd" in
            logs)
                case "$prev" in
                    -p|--priority) words='error warning info' ;;
                    -n|--lines|--since-minutes) ;;
                    *) words='--lines --follow --boot --priority --since-minutes' ;;
                esac ;;
            watch)
                case "$prev" in
                    --count|--interval) ;;
                    *) words='--interval --count --json' ;;
                esac ;;
            restore|restore-archive|apply|import-archive)
                if (( COMP_CWORD == 3 )) && [[ $cmd != restore ]]; then files=1
                elif (( COMP_CWORD == 4 )); then words='--dry-run'
                elif (( COMP_CWORD == 5 )) && [[ $prev == --dry-run ]]; then words='--json'
                fi ;;
            export-link)
                # Bash can split host:port into several words at colons.
                case "$prev" in
                    eco|fast|aggressive|ultraspeed) files=1 ;;
                    *) if (( COMP_CWORD >= 4 )); then words='eco fast aggressive ultraspeed'; fi ;;
                esac ;;
            check-pair)
                if [[ $prev == --link ]]; then files=1
                elif (( COMP_CWORD == 3 )); then words='--link'; files=1
                else words='--json'
                fi ;;
            addresses) if [[ $prev == --public ]]; then words='--json'; fi ;;
            suggest-port|status|doctor|validate|inspect-link|verify-backup|backup-all|backup|backups|start|stop|restart|enable|disable)
                words='--json' ;;
        esac
    fi
    if (( names )); then
        # Only filenames visible to the current shell. Never invoke sudo or systemctl.
        while IFS= read -r file; do
            [[ -f $file && ! -L $file ]] || continue
            name=${file##*/}
            name=${name%.toml}
            [[ $name =~ ^[a-z0-9]+(-[a-z0-9]+)*$ && ${#name} -le 48 && $name == "$cur"* ]] || continue
            COMPREPLY+=("$name")
        done < <(compgen -G '@CONFIG_DIR@/*.toml')
    fi
    for item in $words; do
        [[ $item == "$cur"* ]] || continue
        if [[ $item == --* && " ${COMP_WORDS[*]:1:COMP_CWORD-1} " == *" $item "* ]]; then continue; fi
        COMPREPLY+=("$item")
    done
    if (( files )); then
        compopt -o filenames 2>/dev/null || true
        while IFS= read -r file; do COMPREPLY+=("$file"); done < <(compgen -f -- "$cur")
    fi
    return 0
}
complete -F _jafar_tunnel_complete jafar-tunnel
