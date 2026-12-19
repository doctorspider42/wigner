-- osacompile -o "$HOME/Applications/Wigner.app" wigner_mac.applescript
on run
    set homeDir to quoted form of (POSIX path of (path to home folder) & ".wigner")
    set prefix to "cd " & homeDir & " && "
    set paused to (do shell script prefix & "if test -e disabled; then echo yes; else echo no; fi") is "yes"
    if paused then
        set actionLabel to "Włącz"
        set details to "Wyłączone na tym Macu" & return & return & "Po włączeniu Wigner na PC sam połączy się z tym Makiem."
    else
        set actionLabel to "Wyłącz"
        set workers to do shell script prefix & "for item in Basal:47810 ASR:47815; do if /usr/bin/curl -fs --max-time 1 http://127.0.0.1:${item#*:}/health >/dev/null; then echo \"${item%:*}  ·  gotowy\"; else echo \"${item%:*}  ·  brak odpowiedzi\"; fi; done"
        set details to "Włączone na tym Macu" & return & return & workers & return & return & "Wyłączenie przeniesie obliczenia na PC i zablokuje ponowne połączenie do czasu włączenia."
    end if
    set choice to display dialog details with title "Wigner" buttons {"Zamknij", actionLabel} default button "Zamknij" cancel button "Zamknij" with icon note
    if button returned of choice is actionLabel then
        if paused then
            do shell script prefix & "rm -f disabled"
            display notification "PC połączy się automatycznie, gdy nasłuch będzie włączony." with title "Wigner · włączono"
        else
            do shell script prefix & "touch disabled"
            display notification "Basal i rozpoznawanie mowy kończą pracę na Macu." with title "Wigner · wyłączono"
        end if
    end if
end run
