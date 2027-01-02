//! 遮蔽範圍的底線：這一批命令列，1.5.0 遮到的這版都要遮到。
//! 右邊是 1.5.0實際的輸出，固定不再改。

use super::redact;

/// 從輸出推回原文的哪些位元組被換成 `***`。
fn hidden(line: &str, output: &str) -> Vec<usize> {
    let mut parts = output.split("***");
    let mut at = parts.next().map_or(0, str::len);
    let parts: Vec<&str> = parts.collect();
    let mut found = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let next = if index + 1 == parts.len() {
            line.len() - part.len()
        } else {
            let from = line.ceil_char_boundary(at + 1);
            from + line[from..]
                .find(part)
                .expect("output does not match the line")
        };
        found.extend(at..next);
        at = next + part.len();
    }
    found
}

#[test]
fn nothing_hidden_by_1_5_0_shows_now() {
    for (line, before) in BEFORE {
        let now = redact(line);
        let kept = hidden(line, &now);
        let shown = hidden(line, before)
            .into_iter()
            .any(|at| !kept.contains(&at));
        assert!(!shown, "{line}\n1.5.0: {before}\n  now: {now}");
    }
}

const BEFORE: [(&str, &str); 125] = [
    (
        r#"a.exe --password hunter2 -v"#,
        r#"a.exe --password *** -v"#,
    ),
    (r#"a.exe --password=hunter2"#, r#"a.exe --password=***"#),
    (
        r#"a.exe --password="hu nter2""#,
        r#"a.exe --password="***""#,
    ),
    (
        r#"a.exe --client-secret "a b c""#,
        r#"a.exe --client-secret "***""#,
    ),
    (r#"tool /p:hunter2"#, r#"tool /p:***"#),
    (r#"tool /P hunter2"#, r#"tool /P ***"#),
    (
        r#"schtasks /create /rp hunter2"#,
        r#"schtasks /create /rp ***"#,
    ),
    (r#"app token=abc123 x"#, r#"app token=*** x"#),
    (r#"app "API_KEY=abc""#, r#"app "API_KEY=***""#),
    (r#"app -DdbPassword=abc"#, r#"app -DdbPassword=***"#),
    (
        r#"app "Server=x;User Id=me;Password=p@ss;Db=y""#,
        r#"app "Server=x;User Id=me;Password=***;Db=y""#,
    ),
    (
        r#"curl -H "Authorization: Bearer abc.def" https://x"#,
        r#"curl -H "Authorization: Bearer ***" https://x"#,
    ),
    (
        r#"curl -H Authorization:Bearer abc https://x"#,
        r#"curl -H Authorization:Bearer *** https://x"#,
    ),
    (
        r#"app --header Authorization: Basic dXNlcg=="#,
        r#"app --header Authorization: Basic ***"#,
    ),
    (r#"app -H "X-Api-Key: abc""#, r#"app -H "X-Api-Key: ***""#),
    (
        r#"git clone https://me:hunter2@example.com/r.git"#,
        r#"git clone https://me:***@example.com/r.git"#,
    ),
    (
        r#"git clone https://abcdefghijklmnop1234@example.com/r"#,
        r#"git clone https://***@example.com/r"#,
    ),
    (
        r#"app https://x.test/a?user=me&access_token=abc&n=1"#,
        r#"app https://x.test/a?user=me&access_token=***&n=1"#,
    ),
    (
        r#"curl -u me:hunter2 https://x"#,
        r#"curl -u me:*** https://x"#,
    ),
    (r#"mysql -uroot -phunter2 db"#, r#"mysql -uroot -p*** db"#),
    (r#"sshpass -p hunter2 ssh h"#, r#"sshpass -p *** ssh h"#),
    (
        r#"app --config x sk-ant-api03-abcdefghijklmnop"#,
        r#"app --config x ***"#,
    ),
    (r#"a.exe --password "-abc""#, r#"a.exe --password "***""#),
    (r#"a.exe --password -abc -v"#, r#"a.exe --password *** -v"#),
    (r#"a.exe --password "--abc""#, r#"a.exe --password "***""#),
    (r#"a.exe --password='a b' x"#, r#"a.exe --password='***' x"#),
    (r#"tool /p:abc="#, r#"tool /p:***"#),
    (
        r#"app --header="Authorization: Bearer x" u"#,
        r#"app --header="Authorization: Bearer ***" u"#,
    ),
    (
        r#"curl -H"Authorization: Bearer x" u"#,
        r#"curl -H"Authorization: Bearer ***" u"#,
    ),
    (
        r#"curl -uuser:pass https://x"#,
        r#"curl -uuser:*** https://x"#,
    ),
    (r#"mysqldump -phunter2 db"#, r#"mysqldump -p*** db"#),
    (
        r#"sqlcmd -S s -U me -P hunter2"#,
        r#"sqlcmd -S s -U me -P ***"#,
    ),
    (r#"sqlcmd -Phunter2"#, r#"sqlcmd -P***"#),
    (r#"docker login -p "-abc""#, r#"docker login -p "***""#),
    (
        r#""docker" "login" -u me -p hunter2"#,
        r#""docker" "login" -u me -p ***"#,
    ),
    (r#"tool /p "/abc""#, r#"tool /p "***""#),
    (
        r#"docker login -u me -p hunter2"#,
        r#"docker login -u me -p ***"#,
    ),
    (r#"plink -pw hunter2 h"#, r#"plink -pw *** h"#),
    (
        r#"pscp -pw hunter2 -P 22 a h:"#,
        r#"pscp -pw *** -P 22 a h:"#,
    ),
    (r#"sshpass -phunter2 ssh h"#, r#"sshpass -p*** ssh h"#),
    (r#"7z a -phunter2 out.7z dir"#, r#"7z a -p*** out.7z dir"#),
    (
        r#"cmd /c "app --password hunter2""#,
        r#"cmd /c "app --password hunter2""#,
    ),
    (
        r#"powershell -Command "app --token hunter2""#,
        r#"powershell -Command "app --token hunter2""#,
    ),
    (
        r#"pwsh.exe -NoProfile -c "app --token hunter2""#,
        r#"pwsh.exe -NoProfile -c "app --token hunter2""#,
    ),
    (
        r#"bash -c "app --secret hunter2""#,
        r#"bash -c "app --secret hunter2""#,
    ),
    (
        r#""C:\Program Files\Git\bin\sh.exe" -c 'app --secret hunter2'"#,
        r#""C:\Program Files\Git\bin\sh.exe" -c 'app --secret hunter2'"#,
    ),
    (
        r#"cmd /c "curl -H \"Authorization: Bearer abc\" https://x""#,
        r#"cmd /c "curl -H \"Authorization: Bearer ***""#,
    ),
    (
        r#"cmd /c "mysql -phunter2 db""#,
        r#"cmd /c "mysql -phunter2 db""#,
    ),
    (
        r#"C:\Windows\system32\cmd.exe /d /s /k "ping x >nul & rem --password FAKE01 --token FAKE02 --token=FAKE03 /password:FAKE08 Authorization: Bearer FAKE11""#,
        r#"C:\Windows\system32\cmd.exe /d /s /k "ping x >nul & rem --password FAKE01 --token FAKE02 --token=*** /password:FAKE08 Authorization: Bearer FAKE11""#,
    ),
    (
        r#"cmd /c "cd x&&mysql -phunter2|findstr a;sshpass -p hunter3 h""#,
        r#"cmd /c "cd x&&mysql -phunter2|findstr a;sshpass -p hunter3 h""#,
    ),
    (
        r#"cmd /c mysql -phunter2 db"#,
        r#"cmd /c mysql -phunter2 db"#,
    ),
    (
        r#"cmd /c ""C:\Program Files\x\mysql.exe" -phunter2 db""#,
        r#"cmd /c ""C:\Program Files\x\mysql.exe" -phunter2 db""#,
    ),
    (
        r#"bash -c "sh -c \"app --token hunter2\"""#,
        r#"bash -c "sh -c \"app --token ***"""#,
    ),
    (
        r#"cmd /c "app --password \"a b\" -v""#,
        r#"cmd /c "app --password \"a b\" -v""#,
    ),
    (
        r#"cmd /c "git clone https://me:a;b@example.com/r""#,
        r#"cmd /c "git clone https://me:***@example.com/r""#,
    ),
    (
        r#"cmd /c ""C:\Program Files\App\app.exe" --type=renderer""#,
        r#"cmd /c ""C:\Program Files\App\app.exe" --type=renderer""#,
    ),
    (
        r#"cmd /c "C:\Program Files\a b\pass word\x.exe""#,
        r#"cmd /c "C:\Program Files\a b\pass word\x.exe""#,
    ),
    (
        r#"cmd /c "docker run -p 8080:80 image""#,
        r#"cmd /c "docker run -p 8080:80 image""#,
    ),
    (
        r#"cmd /c "docker login && docker run -p 8080:80 image""#,
        r#"cmd /c "docker login && docker run -p 8080:80 image""#,
    ),
    (
        r#"cmd /c "git commit -m \"fix the --password handling\"""#,
        r#"cmd /c "git commit -m \"fix the --password ***"""#,
    ),
    (
        r#"bash -c 'git commit -m "a & mysql -phunter2"'"#,
        r#"bash -c 'git commit -m "a & mysql -phunter2"'"#,
    ),
    (
        r#"powershell -File a.ps1 -Name "mysql -phunter2""#,
        r#"powershell -File a.ps1 -Name "mysql -phunter2""#,
    ),
    (r#"app -c "mysql -phunter2""#, r#"app -c "mysql -phunter2""#),
    (r#"cmd /c "mysql" "#, r#"cmd /c "mysql" "#),
    (r#"cmd /c"#, r#"cmd /c"#),
    (r#"cmd /c ""#, r#"cmd /c ""#),
    (
        r#"cmd  /c "ping -n 600 127.0.0.1 >nul & rem --password FAKE01 --token FAKE02 --token=FAKE03 /password:FAKE08 Authorization: Bearer FAKE11""#,
        r#"cmd  /c "ping -n 600 127.0.0.1 >nul & rem --password FAKE01 --token FAKE02 --token=*** /password:FAKE08 Authorization: Bearer FAKE11""#,
    ),
    (
        r#"cmd /c "app --api-key FAKE04 --secret FAKE05""#,
        r#"cmd /c "app --api-key FAKE04 --secret FAKE05""#,
    ),
    (
        r#"cmd /c "app --token=DEMO|more""#,
        r#"cmd /c "app --token=***""#,
    ),
    (
        r#"cmd /c app --token=DEMO|more"#,
        r#"cmd /c app --token=***"#,
    ),
    (
        r#"cmd /c "app token=DEMO&echo ok""#,
        r#"cmd /c "app token=***&echo ok""#,
    ),
    (
        r#"bash -c "app --password DEMO;echo ok""#,
        r#"bash -c "app --password DEMO;echo ok""#,
    ),
    (
        r#"cmd /c "app --password=\"a|b\" -v""#,
        r#"cmd /c "app --password=***"a|b\" -v""#,
    ),
    (r#"app --password=a|b;c"#, r#"app --password=***"#),
    (
        r#"cmd.exe /d /s /c "app --dir "C:\a b" --token hunter2""#,
        r#"cmd.exe /d /s /c "app --dir "C:\a b" --token hunter2""#,
    ),
    (
        r#"cmd /c "a.exe" --password "h""#,
        r#"cmd /c "a.exe" --password "***""#,
    ),
    (
        r#"cmd /c "C:\x y\mysql.exe" -phunter2"#,
        r#"cmd /c "C:\x y\mysql.exe" -phunter2"#,
    ),
    (
        r#"cmd /c "docker -H tcp://h login -u me -p hunter2""#,
        r#"cmd /c "docker -H tcp://h login -u me -p hunter2""#,
    ),
    (
        r#"cmd /c "git commit -m x && app --password hunter2""#,
        r#"cmd /c "git commit -m x && app --password hunter2""#,
    ),
    (
        r#"cmd /c "docker run -p 8080:80 --name login nginx""#,
        r#"cmd /c "docker run -p 8080:80 --name login nginx""#,
    ),
    (
        r#"docker run -p 8080:80 --name login nginx"#,
        r#"docker run -p *** --name login nginx"#,
    ),
    (
        r#"bash -c "docker run -p 8080:80 --name login nginx""#,
        r#"bash -c "docker run -p 8080:80 --name login nginx""#,
    ),
    (
        r#"git commit -m "document --token=VALUE syntax""#,
        r#"git commit -m "document --token=*** syntax""#,
    ),
    (
        r#"git -C "D:\my repo" commit -am "use --password x""#,
        r#"git -C "D:\my repo" commit -am "use --password x""#,
    ),
    (
        r#"git commit --message="token=VALUE""#,
        r#"git commit --message="token=***""#,
    ),
    (
        r#"cmd /c "git commit -m \"document --token=VALUE syntax\"""#,
        r#"cmd /c "git commit -m \"document --token=*** syntax\"""#,
    ),
    (
        r#"cmd /c git commit -m "token=VALUE""#,
        r#"cmd /c git commit -m "token=***""#,
    ),
    (
        r#"bash -c 'git commit -m "document --token=VALUE syntax"'"#,
        r#"bash -c 'git commit -m "document --token=*** syntax"'"#,
    ),
    (
        r#"cmd.exe /d /s /c "git commit -m "fix: remove --password flag"""#,
        r#"cmd.exe /d /s /c "git commit -m "fix: remove --password ***"""#,
    ),
    (
        r#"cmd /d /s /c "jest -t "handles --token refresh"""#,
        r#"cmd /d /s /c "jest -t "handles --token ***"""#,
    ),
    (
        r#"cmd /d /s /c ""C:\Program Files\nodejs\npm.cmd" run dev""#,
        r#"cmd /d /s /c ""C:\Program Files\nodejs\npm.cmd" run dev""#,
    ),
    (
        r#""C:\Program Files\App\app.exe" --type=renderer --max-tokens 100"#,
        r#""C:\Program Files\App\app.exe" --type=renderer --max-tokens 100"#,
    ),
    (r#"ssh -p 22 me@host"#, r#"ssh -p 22 me@host"#),
    (
        r#"docker run -p 8080:80 image"#,
        r#"docker run -p 8080:80 image"#,
    ),
    (r#"npm -p 80"#, r#"npm -p 80"#),
    (r#"app --no-password file"#, r#"app --no-password file"#),
    (r#"app --password --verbose"#, r#"app --password --verbose"#),
    (r#"app --no-password=false"#, r#"app --no-password=false"#),
    (
        r#"docker run -u 1000:1000 image"#,
        r#"docker run -u 1000:1000 image"#,
    ),
    (
        r#"msbuild /p:Configuration=Release"#,
        r#"msbuild /p:Configuration=Release"#,
    ),
    (
        r#"app --no-password --verbose"#,
        r#"app --no-password --verbose"#,
    ),
    (
        r#"git clone git@example.com:me/r.git"#,
        r#"git clone git@example.com:me/r.git"#,
    ),
    (
        r#"cmd /c "mysql -phunter2 db" > out.txt"#,
        r#"cmd /c "mysql -phunter2 db" > out.txt"#,
    ),
    (
        r#"cmd /c "app --password x" && echo ok"#,
        r#"cmd /c "app --password x" && echo ok"#,
    ),
    (
        r#"cmd /c ""C:\x\tool.exe" --password h" 2>&1"#,
        r#"cmd /c ""C:\x\tool.exe" --password h" 2>&1"#,
    ),
    (
        r#"git commit -m "see https://me:pw@host""#,
        r#"git commit -m "see https://me:***@host""#,
    ),
    (
        r#"git commit -m "revoke ghp_A1b2C3d4E5f6G7h8J9k0""#,
        r#"git commit -m "revoke ***""#,
    ),
    (
        r#"cmd /c "git commit -m \"see https://me:pw@host\"""#,
        r#"cmd /c "git commit -m \"see https://me:***@host\"""#,
    ),
    (
        r#"powershell -File x.ps1 -Password Ab&12xy"#,
        r#"powershell -File x.ps1 -Password ***"#,
    ),
    (
        r#"cmd /c app --password Ab;12"#,
        r#"cmd /c app --password ***"#,
    ),
    (
        r#"cmd /c app --password Ab^&12"#,
        r#"cmd /c app --password ***"#,
    ),
    (
        r#"bash -c "app --password=demo\|tail""#,
        r#"bash -c "app --password=***""#,
    ),
    (
        r#"cmd /d /s /c "app --format " %s" --password DEMO""#,
        r#"cmd /d /s /c "app --format " %s" --password DEMO""#,
    ),
    (
        r#"cmd /c "app --password x" && app2 "y""#,
        r#"cmd /c "app --password x" && app2 "y""#,
    ),
    (
        r#"cmd /c "git commit -m x" && app --password h"#,
        r#"cmd /c "git commit -m x" && app --password ***"#,
    ),
    (
        r#"cmd /c "git commit -m x && app --password h" > log.txt"#,
        r#"cmd /c "git commit -m x && app --password h" > log.txt"#,
    ),
    (
        r#"cmd /c "docker login -p hunter2" > out.txt"#,
        r#"cmd /c "docker login -p hunter2" > out.txt"#,
    ),
    (
        r#"docker --context x login -p hunter2"#,
        r#"docker --context x login -p ***"#,
    ),
    (
        r#"powershell -c "app -Password a`|b""#,
        r#"powershell -c "app -Password a`|b""#,
    ),
    (
        r#"bash -c "app --password x" arg0 --token y"#,
        r#"bash -c "app --password x" arg0 --token ***"#,
    ),
    (
        r#"cmd /d /s /c "git commit -m "fix: remove --password flag"""#,
        r#"cmd /d /s /c "git commit -m "fix: remove --password ***"""#,
    ),
    (
        r#"git commit -m "Authorization: Bearer ghp_A1b2C3d4E5f6G7h8J9k0""#,
        r#"git commit -m "Authorization: Bearer ***""#,
    ),
    (
        r#"cmd /s /c "sqlcmd -S . -U me -P Ab;12""#,
        r#"cmd /s /c "sqlcmd -S . -U me -P Ab;12""#,
    ),
    (
        r#"powershell -File .\deploy.ps1 -Command Deploy -Password Ab&12"#,
        r#"powershell -File .\deploy.ps1 -Command Deploy -Password ***"#,
    ),
    (
        r#"cmd /c app --token=DEMO|more"#,
        r#"cmd /c app --token=***"#,
    ),
];
